"""Release safety checks: opt-out, ordering, and failure propagation (no real keys)."""
import importlib.util
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

PACKAGING = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(PACKAGING))
import signing
spec = importlib.util.spec_from_file_location("emerald_packaging", PACKAGING / "package.py")
packager = importlib.util.module_from_spec(spec)
spec.loader.exec_module(packager)

MAC_ENV = {"EMERALD_MACOS_SIGNING": "true", "MACOS_SIGNING_IDENTITY": "Developer ID Application: Test",
           "MACOS_INSTALLER_IDENTITY": "Developer ID Installer: Test", "EMERALD_SIGNING_KEYCHAIN": "/tmp/test.keychain",
           "EMERALD_MACOS_NOTARIZE": "true", "EMERALD_NOTARY_PROFILE": "test"}
WIN_ENV = {"EMERALD_WINDOWS_SIGNING": "true", "WINDOWS_SIGNING_THUMBPRINT": "A" * 40,
           "WINDOWS_SIGNING_TIMESTAMP_URL": "http://timestamp.example.test"}


class SigningTests(unittest.TestCase):
    def test_default_does_not_require_keys_or_call_native_signing_tools(self):
        for system in ("Linux", "Windows", "Darwin"):
            with self.subTest(system=system), patch.dict(os.environ, {}, clear=True), patch("platform.system", return_value=system), patch("subprocess.run") as run:
                signer = signing.Signing()
                signer.windows(Path("a.exe")); signer.mac_code(Path("a.app")); signer.notarize(Path("a.dmg"))
                self.assertEqual(signer.pkg_options(), [])
                run.assert_not_called()
                self.assertFalse(signer.signed); self.assertFalse(signer.notarized)

    def test_opt_in_with_missing_credentials_fails(self):
        for system, env in [("Windows", {"EMERALD_WINDOWS_SIGNING": "true"}),
                            ("Darwin", {"EMERALD_MACOS_SIGNING": "true"}),
                            ("Darwin", {"EMERALD_MACOS_NOTARIZE": "true"}),
                            ("Windows", {"EMERALD_WINDOWS_SIGNING": "typo"})]:
            with self.subTest(system=system, env=env), patch.dict(os.environ, env, clear=True), patch("platform.system", return_value=system):
                with self.assertRaises(ValueError): signing.Signing()

    def exercise_package(self, system, env, binary, fail=None, accepted=True):
        temp = tempfile.TemporaryDirectory(); self.addCleanup(temp.cleanup)
        root = Path(temp.name); (root / "target/release").mkdir(parents=True)
        source = root / "target/release" / (binary + (".exe" if system == "Windows" else "")); source.write_bytes(b"payload")
        (root / "dist").mkdir(); (root / "stage").mkdir(); (root / "assets").mkdir()
        for size in (16, 32, 64, 128, 256, 512): (root / f"assets/emerald-{size}.png").write_bytes(b"icon")
        calls = []
        def native(args, check=True, stdout=None, **kwargs):
            args = [str(x) for x in args]; calls.append(args)
            if fail and fail(args): raise subprocess.CalledProcessError(1, args)
            if "notarytool" in args and "submit" in args:
                json.dump({"status": "Accepted" if accepted else "Invalid", "id": "test-id"}, stdout)
            return subprocess.CompletedProcess(args, 0)
        with patch.dict(os.environ, env, clear=True), patch("platform.system", return_value=system), patch("platform.machine", return_value="arm64"), patch.object(packager, "root", root), patch.object(packager, "dist", root / "dist"), patch("subprocess.run", side_effect=native):
            signer = signing.Signing()
            try:
                packager.package(binary, root / "stage", signer)
                signer.report(root / "dist")
            except Exception as error:
                return calls, root, error
        return calls, root, None

    def test_unsigned_windows_and_mac_packages_still_build_without_native_signing(self):
        for system in ("Windows", "Darwin"):
            for binary in ("emerald", "emerald-server"):
                with self.subTest(system=system, binary=binary):
                    calls, root, error = self.exercise_package(system, {}, binary)
                    self.assertIsNone(error)
                    self.assertFalse(any(c[0] in ("pwsh", "xcrun", "spctl") for c in calls))
                    # Without a certificate the app bundle is only sealed ad hoc ("--sign -"), so Apple Silicon opens it.
                    sealed = [c for c in calls if c[0] == "codesign" and "--sign" in c]
                    self.assertEqual(len(sealed), 1 if (system, binary) == ("Darwin", "emerald") else 0)
                    self.assertTrue(all(c[c.index("--sign") + 1] == "-" for c in sealed))
                    report = json.loads(next((root / "dist").glob("signing-*.json")).read_text())
                    self.assertFalse(report["code_signed"]); self.assertFalse(report["notarized"])

    def test_windows_payload_is_signed_before_msi_then_msi_is_signed(self):
        for binary in ("emerald", "emerald-server"):
            calls, _, error = self.exercise_package("Windows", WIN_ENV, binary)
            self.assertIsNone(error)
            self.assertEqual([c[0] for c in calls], ["pwsh", "wix", "pwsh"])
            self.assertTrue(calls[0][-1].endswith(binary + ".exe")); self.assertTrue(calls[-1][-1].endswith(binary + ".msi"))

    def test_signing_failure_prevents_packaging_and_success_report(self):
        calls, root, error = self.exercise_package("Windows", WIN_ENV, "emerald", fail=lambda c: c[0] == "pwsh")
        self.assertIsInstance(error, subprocess.CalledProcessError)
        self.assertFalse(any(c[0] == "wix" for c in calls))
        self.assertFalse(list((root / "dist").glob("signing-*.json")))

    def test_macos_nested_items_stapled_before_dmg_is_created(self):
        for binary in ("emerald", "emerald-server"):
            calls, root, error = self.exercise_package("Darwin", MAC_ENV, binary)
            self.assertIsNone(error)
            create = next(i for i, c in enumerate(calls) if c[0] == "hdiutil")
            staples = [i for i, c in enumerate(calls) if c[:3] == ["xcrun", "stapler", "validate"]]
            self.assertEqual(len(staples), 2)
            self.assertLess(staples[0], create); self.assertGreater(staples[1], create)
            if binary == "emerald-server":
                pkg = next(c for c in calls if c[0] == "pkgbuild"); self.assertIn("--sign", pkg)
                self.assertTrue(any(c[:2] == ["pkgutil", "--check-signature"] for c in calls))
            self.assertTrue(json.loads(next((root / "dist").glob("signing-*.json")).read_text())["notarized"])

    def test_rejected_notarization_stops_before_outer_dmg_or_report(self):
        calls, root, error = self.exercise_package("Darwin", MAC_ENV, "emerald", accepted=False)
        self.assertIsInstance(error, RuntimeError)
        self.assertFalse(any(c[0] == "hdiutil" for c in calls))
        self.assertFalse(list((root / "dist").glob("signing-*.json")))

    def test_stapling_verification_failure_never_reports_notarized(self):
        _, root, error = self.exercise_package("Darwin", MAC_ENV, "emerald", fail=lambda c: c[:3] == ["xcrun", "stapler", "validate"])
        self.assertIsInstance(error, subprocess.CalledProcessError)
        self.assertFalse(list((root / "dist").glob("signing-*.json")))

    def test_macos_signing_can_be_used_without_notarization(self):
        calls, _, error = self.exercise_package("Darwin", {**MAC_ENV, "EMERALD_MACOS_NOTARIZE": "false"}, "emerald-server")
        self.assertIsNone(error); self.assertTrue(any(c[0] == "codesign" for c in calls))
        self.assertFalse(any(c[0] == "xcrun" for c in calls))

    def test_release_summary_requires_all_platform_results(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            with self.assertRaises(FileNotFoundError): signing.summary(root)
            for target in ("windows-x64", "macos-arm64", "macos-x86_64"):
                (root / f"signing-{target}.json").write_text(json.dumps({"target": target, "code_signed": False, "notarized": False}))
            signing.summary(root)
            self.assertEqual(len(json.loads((root / "SIGNING.json").read_text())), 3)
            entry = root / "signing-windows-x64.json"; data = json.loads(entry.read_text()); data["notarized"] = True; entry.write_text(json.dumps(data))
            with self.assertRaises(ValueError): signing.summary(root)


if __name__ == "__main__": unittest.main()
