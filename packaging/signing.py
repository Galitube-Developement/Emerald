"""Opt-in signing for packaging. No certificates or network access when disabled."""
import json
import os
import platform
import subprocess
import sys
import tempfile
from pathlib import Path


def run(*args):
    subprocess.run([str(a) for a in args], check=True)


def enabled(name):
    value = os.environ.get(name, "false").lower()
    if value not in ("", "false", "true"):
        raise ValueError(f"{name} must be true or false")
    return value == "true"


def require(name):
    value = os.environ.get(name)
    if not value:
        raise ValueError(f"Signing enabled but {name} is missing")
    return value


class Signing:
    def __init__(self):
        self.system = platform.system()
        self.signed = enabled("EMERALD_WINDOWS_SIGNING") if self.system == "Windows" else (
            enabled("EMERALD_MACOS_SIGNING") if self.system == "Darwin" else False)
        self.notarized = enabled("EMERALD_MACOS_NOTARIZE") if self.system == "Darwin" else False
        if self.notarized and not self.signed:
            raise ValueError("macOS notarization requires macOS signing")
        if self.signed and self.system == "Windows":
            self.thumbprint = require("WINDOWS_SIGNING_THUMBPRINT")
            self.timestamp = require("WINDOWS_SIGNING_TIMESTAMP_URL")
        elif self.signed and self.system == "Darwin":
            self.identity = require("MACOS_SIGNING_IDENTITY")
            self.installer_identity = require("MACOS_INSTALLER_IDENTITY")
            self.keychain = require("EMERALD_SIGNING_KEYCHAIN")
            if self.notarized:
                self.profile = require("EMERALD_NOTARY_PROFILE")

    def windows(self, path):
        if not self.signed:
            return
        script = Path(__file__).with_name("sign-windows.ps1")
        run("pwsh", "-NoProfile", "-File", script, "-Path", path)

    def mac_code(self, path, runtime=True):
        if not self.signed:
            return
        options = ["--options", "runtime"] if runtime else []
        run("codesign", "--force", "--timestamp", *options, "--sign", self.identity,
            "--keychain", self.keychain, path)
        run("codesign", "--verify", "--deep", "--strict", "--verbose=2", path)

    def pkg_options(self):
        if not self.signed:
            return []
        return ["--sign", self.installer_identity, "--keychain", self.keychain, "--timestamp"]

    def notarize(self, path, app=False):
        if not self.notarized:
            return
        with tempfile.TemporaryDirectory() as temp:
            upload = path
            if app:
                upload = Path(temp) / "app.zip"
                run("ditto", "-c", "-k", "--keepParent", path, upload)
            result_path = Path(temp) / "notary.json"
            # Keep JSON off the command line; never print credentials or notary profiles.
            with result_path.open("w") as output:
                subprocess.run(["xcrun", "notarytool", "submit", str(upload),
                                "--keychain-profile", self.profile, "--keychain", self.keychain,
                                "--wait", "--timeout", "30m", "--output-format", "json"],
                               check=True, stdout=output)
            result = json.loads(result_path.read_text())
            if result.get("status") != "Accepted":
                raise RuntimeError(f"Notarization was not accepted (submission {result.get('id', 'unknown')})")
        run("xcrun", "stapler", "staple", path)
        run("xcrun", "stapler", "validate", path)
        if app:
            run("spctl", "--assess", "--type", "execute", "--verbose=2", path)
        elif path.suffix == ".pkg":
            run("spctl", "--assess", "--type", "install", "--verbose=2", path)
        else:
            run("spctl", "--assess", "--type", "open", "--context", "context:primary-signature",
                "--verbose=2", path)

    def report(self, dist):
        if self.system not in ("Windows", "Darwin"):
            return
        target = "windows-x64" if self.system == "Windows" else "macos-" + platform.machine().replace("aarch64", "arm64")
        (dist / f"signing-{target}.json").write_text(json.dumps({
            "target": target, "code_signed": self.signed, "notarized": self.notarized,
            "scope": "client and server payloads and installers",
        }, indent=2) + "\n")


def summary(directory):
    result = {}
    for target in ("windows-x64", "macos-arm64", "macos-x86_64"):
        entry = json.loads((directory / f"signing-{target}.json").read_text())
        if entry.get("target") != target or type(entry.get("code_signed")) is not bool or type(entry.get("notarized")) is not bool:
            raise ValueError(f"Invalid signing result: {target}")
        if entry["notarized"] and (target == "windows-x64" or not entry["code_signed"]):
            raise ValueError(f"Invalid notarization result: {target}")
        result[target] = entry
    (directory / "SIGNING.json").write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("--summary", "--describe"):
        raise SystemExit("usage: signing.py --summary DIRECTORY | --describe SIGNING.json")
    if sys.argv[1] == "--summary":
        summary(Path(sys.argv[2]))
    else:
        for target, entry in json.loads(Path(sys.argv[2]).read_text()).items():
            print(f"- {target}: code signing {'verified' if entry['code_signed'] else 'not enabled'}; "
                  f"macOS notarization/stapling {'verified' if entry['notarized'] else 'not enabled'}.")
