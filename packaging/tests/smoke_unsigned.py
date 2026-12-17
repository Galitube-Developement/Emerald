"""Build real host installers from tiny Rust executables, without release keys."""
import json
import os
import platform
import subprocess
import sys
import tempfile
from pathlib import Path

root = Path(__file__).resolve().parents[2]
env = {**os.environ, "EMERALD_WINDOWS_SIGNING": "false", "EMERALD_MACOS_SIGNING": "false", "EMERALD_MACOS_NOTARIZE": "false"}
binaries = root / "target/release"
binaries.mkdir(parents=True, exist_ok=True)
with tempfile.TemporaryDirectory() as temp:
    source = Path(temp) / "smoke.rs"
    source.write_text('fn main() { println!("packaging smoke test"); }')
    for binary in ("emerald", "emerald-server"):
        output = binaries / (binary + (".exe" if platform.system() == "Windows" else ""))
        subprocess.run(["rustc", str(source), "-o", str(output)], check=True)
subprocess.run([sys.executable, str(root / "packaging/package.py")], cwd=root, env=env, check=True)
kind = {"Windows": "msi", "Darwin": "dmg", "Linux": "deb"}[platform.system()]
packages = sorted((root / "dist").glob("*." + kind))
if len(packages) != 2 or not all(p.stat().st_size > 0 for p in packages):
    raise SystemExit("Expected both client and server installers")
for report in (root / "dist").glob("signing-*.json"):
    data = json.loads(report.read_text())
    if data["code_signed"] or data["notarized"]:
        raise SystemExit("An opt-out smoke build must not claim signing/notarization")
for package in packages:
    if kind == "dmg": subprocess.run(["hdiutil", "imageinfo", str(package)], check=True)
    if kind == "deb": subprocess.run(["dpkg-deb", "--info", str(package)], check=True)
print("Unsigned native client/server packaging passed; no signing credentials were used.")
