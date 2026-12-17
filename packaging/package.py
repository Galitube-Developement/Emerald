"""Build packages for the host OS from the release binaries."""
import os
import platform
import shutil
import subprocess
import tempfile
import uuid
from pathlib import Path
from signing import Signing

root = Path(__file__).resolve().parents[1]
dist = root / "dist"
dist.mkdir(exist_ok=True)

def cargo_version():
    for line in (root / "Cargo.toml").read_text().splitlines():
        if line.startswith("version"):
            return line.split('"')[1]
    raise RuntimeError("no version in Cargo.toml")

# Betas and nightly builds set EMERALD_VERSION, such as 2.4.1-nightly.57.
version = os.environ.get("EMERALD_VERSION") or cargo_version()
# Installers that only take numbers get the release it leads up to; Debian sorts "~" before
# the release, so 2.4.1~nightly.57 comes before 2.4.1.
msi_version = version.split("-")[0]  # also for macOS bundle and package versions
deb_version = version.replace("-", "~", 1)

def run(*args):
    subprocess.run(args, check=True)

def package(binary, stage, signing):
    system = platform.system()
    source = root / "target/release" / (binary + (".exe" if system == "Windows" else ""))
    client = binary == "emerald"
    title = "Emerald" if client else "Emerald Server"
    if system == "Linux":
        dest = stage / "usr/bin"
        dest.mkdir(parents=True)
        shutil.copy2(source, dest)
        if client:
            apps = stage / "usr/share/applications"
            apps.mkdir(parents=True)
            shutil.copy2(root / "packaging/dev.emerald.Vault.desktop", apps)
            for size in (48, 64, 128, 256, 512):
                icons = stage / f"usr/share/icons/hicolor/{size}x{size}/apps"
                icons.mkdir(parents=True)
                shutil.copy2(root / f"assets/emerald-{size}.png", icons / "dev.emerald.Vault.png")
        meta = stage / "DEBIAN"
        meta.mkdir()
        arch = subprocess.check_output(["dpkg", "--print-architecture"], text=True).strip()
        (meta / "control").write_text(f"Package: {binary}\nVersion: {deb_version}\nArchitecture: {arch}\nMaintainer: Galitube Productions\nDescription: {title} Markdown vault\n")
        stage.chmod(0o755)
        for item in stage.rglob("*"):
            item.chmod(0o755 if item.is_dir() or item == dest / binary else 0o644)
        run("dpkg-deb", "--root-owner-group", "--build", stage, dist / f"{binary}-{arch}.deb")
    elif system == "Darwin":
        import plistlib
        if client:
            app = stage / "Emerald.app/Contents"
            (app / "Resources").mkdir(parents=True)
            dest = app / "MacOS"
            dest.mkdir(parents=True)
            shutil.copy2(source, dest)
            iconset = stage / "Emerald.iconset"
            iconset.mkdir()
            for size in (16, 32, 128, 256, 512):
                shutil.copy2(root / f"assets/emerald-{size}.png", iconset / f"icon_{size}x{size}.png")
                if size < 512:
                    shutil.copy2(root / f"assets/emerald-{size*2}.png", iconset / f"icon_{size}x{size}@2x.png")
            run("iconutil", "-c", "icns", iconset, "-o", app / "Resources/AppIcon.icns")
            shutil.rmtree(iconset)
            (app / "Info.plist").write_bytes(plistlib.dumps(dict(CFBundleExecutable=binary, CFBundleIdentifier="dev.emerald.vault", CFBundlePackageType="APPL", CFBundleName=title, CFBundleVersion=msi_version, CFBundleIconFile="AppIcon.icns")))
            signing.mac_code(dest / binary)
            signing.mac_code(app.parent)
            signing.notarize(app.parent, app=True)
            os.symlink("/Applications", stage / "Applications")
        else:
            dest = stage / "payload/usr/local/bin"
            dest.mkdir(parents=True)
            shutil.copy2(source, dest)
            signing.mac_code(dest / binary)
            installer = stage / "Emerald Server.pkg"
            run("pkgbuild", "--root", stage / "payload", "--identifier", "dev.emerald.server", "--version", msi_version, *signing.pkg_options(), installer)
            if signing.signed:
                run("pkgutil", "--check-signature", installer)
            signing.notarize(installer)
            shutil.rmtree(stage / "payload")
        image = dist / f"{binary}-{platform.machine().replace('aarch64','arm64')}.dmg"
        run("hdiutil", "create", "-ov", "-volname", title, "-srcfolder", stage, image)
        signing.mac_code(image, runtime=False)
        signing.notarize(image)
    elif system == "Windows":
        signing.windows(source)
        upgrade = uuid.uuid5(uuid.NAMESPACE_DNS, binary+".dev.emerald")
        shortcut = ('<Shortcut Id="Launch" Directory="ProgramMenuFolder" Name="Emerald" Advertise="yes" Icon="EmeraldIcon.ico" IconIndex="0"/>' if client else '')
        # The client opens emerald://pair and emerald://connect links from shops and other devices.
        scheme = ('<Component Id="UrlScheme" Guid="*"><RegistryKey Root="HKCR" Key="emerald"><RegistryValue Type="string" Value="URL:Emerald" KeyPath="yes"/><RegistryValue Name="URL Protocol" Type="string" Value=""/><RegistryKey Key="DefaultIcon"><RegistryValue Type="string" Value="&quot;[#AppExe]&quot;,0"/></RegistryKey><RegistryKey Key="shell\\open\\command"><RegistryValue Type="string" Value="&quot;[#AppExe]&quot; &quot;%1&quot;"/></RegistryKey></RegistryKey></Component>' if client else '')
        scheme_ref = '<ComponentRef Id="UrlScheme"/>' if client else ''
        xml = f'''<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs"><Package Name="{title}" Manufacturer="Galitube Productions" Version="{msi_version}" UpgradeCode="{upgrade}" Scope="perMachine"><MajorUpgrade AllowDowngrades="yes"/><MediaTemplate EmbedCab="yes"/><StandardDirectory Id="ProgramMenuFolder"/><Icon Id="EmeraldIcon.ico" SourceFile="{root / "assets/emerald.ico"}"/><Property Id="ARPPRODUCTICON" Value="EmeraldIcon.ico"/><StandardDirectory Id="ProgramFiles64Folder"><Directory Id="INSTALL" Name="{title}"><Component Id="App" Guid="*"><File Id="AppExe" Source="{source}" KeyPath="yes">{shortcut}</File></Component>{scheme}</Directory></StandardDirectory><Feature Id="Main"><ComponentRef Id="App"/>{scheme_ref}</Feature></Package></Wix>'''
        manifest = stage / "installer.wxs"
        manifest.write_text(xml)
        installer = dist / f"{binary}.msi"
        run("wix", "build", "-arch", "x64", manifest, "-o", installer)
        signing.windows(installer)
    else:
        raise RuntimeError(system)

def main():
    signing = Signing()
    for binary in ("emerald", "emerald-server"):
        with tempfile.TemporaryDirectory() as temp:
            package(binary, Path(temp), signing)
    # Emit a status only after both payloads/installers have passed every enabled check.
    signing.report(dist)


if __name__ == "__main__":
    main()
