"""Provision/clean an isolated CI keychain. Invoke only after explicit signing opt-in."""
import base64
import json
import os
import secrets
import shlex
import subprocess
import sys
from pathlib import Path


def run(*args):
    subprocess.run(list(args), check=True)


def require(name):
    value = os.environ.get(name)
    if not value:
        raise ValueError(f"Signing enabled but {name} is missing")
    return value


def main():
    temp = Path(require("RUNNER_TEMP"))
    state = temp / "emerald-keychain-state.json"
    if len(sys.argv) > 1 and sys.argv[1] == "cleanup":
        if state.exists():
            data = json.loads(state.read_text())
            run("security", "list-keychains", "-d", "user", "-s", *data["previous"])
            if Path(data["keychain"]).exists():
                run("security", "delete-keychain", data["keychain"])
            state.unlink()
        return
    identity = require("MACOS_SIGNING_IDENTITY")
    installer = require("MACOS_INSTALLER_IDENTITY")
    if not identity.startswith("Developer ID Application:") or not installer.startswith("Developer ID Installer:"):
        raise ValueError("Use Developer ID Application and Developer ID Installer identities")
    certificate = require("MACOS_SIGNING_P12_BASE64")
    certificate_password = require("MACOS_SIGNING_P12_PASSWORD")
    previous = shlex.split(subprocess.check_output(["security", "list-keychains", "-d", "user"], text=True))
    keychain = str(temp / "emerald-signing.keychain-db")
    state.write_text(json.dumps({"keychain": keychain, "previous": previous}))
    password = secrets.token_hex(32)
    print("::add-mask::" + password, flush=True)
    run("security", "create-keychain", "-p", password, keychain)
    run("security", "set-keychain-settings", "-lut", "21600", keychain)
    run("security", "unlock-keychain", "-p", password, keychain)
    p12 = temp / "emerald-signing.p12"
    try:
        p12.write_bytes(base64.b64decode(certificate, validate=True)); p12.chmod(0o600)
        run("security", "import", str(p12), "-P", certificate_password, "-k", keychain,
            "-T", "/usr/bin/codesign", "-T", "/usr/bin/pkgbuild")
        run("security", "set-key-partition-list", "-S", "apple-tool:,apple:,codesign:", "-s", "-k", password, keychain)
        run("security", "list-keychains", "-d", "user", "-s", keychain, *previous)
    finally:
        p12.unlink(missing_ok=True)
    with Path(require("GITHUB_ENV")).open("a") as env:
        env.write(f"EMERALD_SIGNING_KEYCHAIN={keychain}\n")
        if os.environ.get("EMERALD_MACOS_NOTARIZE", "").lower() == "true":
            api_key = temp / "emerald-notary.p8"
            try:
                api_key.write_bytes(base64.b64decode(require("MACOS_NOTARY_API_KEY_BASE64"), validate=True)); api_key.chmod(0o600)
                run("xcrun", "notarytool", "store-credentials", "emerald-notary", "--keychain", keychain,
                    "--key", str(api_key), "--key-id", require("MACOS_NOTARY_KEY_ID"),
                    "--issuer", require("MACOS_NOTARY_ISSUER_ID"))
            finally:
                api_key.unlink(missing_ok=True)
            env.write("EMERALD_NOTARY_PROFILE=emerald-notary\n")


if __name__ == "__main__":
    # Do not let CalledProcessError print a command line containing keychain/P12 passwords.
    try:
        main()
    except subprocess.CalledProcessError as error:
        raise SystemExit(f"macOS signing setup failed: {error.cmd[0]} exited {error.returncode}") from None
