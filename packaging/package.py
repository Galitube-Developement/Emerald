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
            if signing.signed:
                signing.mac_code(dest / binary)
                signing.mac_code(app.parent)
                signing.notarize(app.parent, app=True)
            else:
                # Seal the finished bundle. The linker signs only the bare binary, so on Apple Silicon a
                # downloaded bundle with that signature is reported as "damaged". Ad-hoc is not notarized.
                run("codesign", "--force", "--deep", "--sign", "-", app.parent)
                run("codesign", "--verify", "--deep", "--strict", app.parent)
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
        # Markdown files list Emerald under "Open with" (it doesn't take over as the default app);
        # one opens on its own in a small window, outside any vault.
        markdown = ('<RegistryKey Root="HKCR" Key="Emerald.Markdown"><RegistryValue Type="string" Value="Markdown file"/><RegistryKey Key="DefaultIcon"><RegistryValue Type="string" Value="&quot;[#AppExe]&quot;,0"/></RegistryKey><RegistryKey Key="shell\\open\\command"><RegistryValue Type="string" Value="&quot;[#AppExe]&quot; &quot;%1&quot;"/></RegistryKey></RegistryKey>'
                    + ''.join(f'<RegistryKey Root="HKCR" Key="{ext}\\OpenWithProgids"><RegistryValue Name="Emerald.Markdown" Type="string" Value=""/></RegistryKey>' for ext in ('.md', '.markdown')))
        # The client opens emerald://pair and emerald://connect links from shops and other devices.
        scheme = ('<Component Id="UrlScheme" Guid="*"><RegistryKey Root="HKCR" Key="emerald"><RegistryValue Type="string" Value="URL:Emerald" KeyPath="yes"/><RegistryValue Name="URL Protocol" Type="string" Value=""/><RegistryKey Key="DefaultIcon"><RegistryValue Type="string" Value="&quot;[#AppExe]&quot;,0"/></RegistryKey><RegistryKey Key="shell\\open\\command"><RegistryValue Type="string" Value="&quot;[#AppExe]&quot; &quot;%1&quot;"/></RegistryKey></RegistryKey>' + markdown + '</Component>' if client else '')
        scheme_ref = '<ComponentRef Id="UrlScheme"/>' if client else ''
        # Where Emerald is installed and (client) where vaults go: asked in the setup wizard and
        # saved in the registry. The next installer, a silent update too, reads them back
        # (AppSearch), so updates keep the folders the user picked.
        key = f"SOFTWARE\\Galitube Productions\\{title}"
        def remember(prop, name):
            return f'<Property Id="{prop}"><RegistrySearch Id="Find{prop}" Root="HKLM" Key="{key}" Name="{name}" Type="raw" Bitness="always64"/></Property>'
        vaults = vaults_value = vault_dialog = ""
        if client:
            vaults = remember("VAULTSDIR", "VaultsDir") + '<StandardDirectory Id="PersonalFolder"><Directory Id="VAULTSDIR" Name="Emerald Vaults"/></StandardDirectory>'
            vaults_value = '<RegistryValue Name="VaultsDir" Type="string" Value="[VAULTSDIR]"/>'
            # The vault folder page, laid out like the standard "Destination Folder" page.
            vault_dialog = """<Dialog Id="VaultDirDlg" Width="370" Height="270" Title="!(loc.InstallDirDlg_Title)">
  <Control Id="Next" Type="PushButton" X="236" Y="243" Width="56" Height="17" Default="yes" Text="!(loc.WixUINext)">
    <Publish Event="SetTargetPath" Value="VAULTSDIR" Order="1"/>
    <Publish Event="NewDialog" Value="VerifyReadyDlg" Order="2"/>
  </Control>
  <Control Id="Back" Type="PushButton" X="180" Y="243" Width="56" Height="17" Text="!(loc.WixUIBack)">
    <Publish Event="NewDialog" Value="InstallDirDlg"/>
  </Control>
  <Control Id="Cancel" Type="PushButton" X="304" Y="243" Width="56" Height="17" Cancel="yes" Text="!(loc.WixUICancel)">
    <Publish Event="SpawnDialog" Value="CancelDlg"/>
  </Control>
  <Control Id="Description" Type="Text" X="25" Y="23" Width="280" Height="15" Transparent="yes" NoPrefix="yes" Text="Choose where Emerald saves your vaults."/>
  <Control Id="Title" Type="Text" X="15" Y="6" Width="200" Height="15" Transparent="yes" NoPrefix="yes" Text="{\\WixUI_Font_Title}Vault folder"/>
  <Control Id="BannerBitmap" Type="Bitmap" X="0" Y="0" Width="370" Height="44" TabSkip="no" Text="!(loc.InstallDirDlgBannerBitmap)"/>
  <Control Id="BannerLine" Type="Line" X="0" Y="44" Width="370" Height="0"/>
  <Control Id="BottomLine" Type="Line" X="0" Y="234" Width="370" Height="0"/>
  <Control Id="FolderLabel" Type="Text" X="20" Y="60" Width="320" Height="40" NoPrefix="yes" Text="New vaults, and vaults you download from a sync server, are saved in this folder. Your notes are plain Markdown files, so pick a place that is backed up. You can change it later in Settings, Vaults."/>
  <Control Id="Folder" Type="PathEdit" X="20" Y="104" Width="320" Height="18" Property="VAULTSDIR"/>
  <Control Id="ChangeFolder" Type="PushButton" X="20" Y="126" Width="56" Height="17" Text="!(loc.InstallDirDlgChange)">
    <Publish Property="_BrowseProperty" Value="VAULTSDIR" Order="1"/>
    <Publish Event="SpawnDialog" Value="BrowseDlg" Order="2"/>
  </Control>
</Dialog>"""
        # The standard "choose a folder" wizard without its license page (MIT, nothing to
        # accept); the client shows the vault folder page after it.
        vault_steps = """
  <Publish Dialog="InstallDirDlg" Control="Next" Event="NewDialog" Value="VaultDirDlg" Order="5" Condition="WIXUI_DONTVALIDATEPATH OR WIXUI_INSTALLDIR_VALID=&quot;1&quot;"/>
  <Publish Dialog="VerifyReadyDlg" Control="Back" Event="NewDialog" Value="VaultDirDlg" Order="5" Condition="NOT Installed"/>""" if client else ""
        ui = f"""<ui:WixUI Id="WixUI_InstallDir" InstallDirectory="INSTALL"/>
<UI>
  {vault_dialog}
  <Publish Dialog="WelcomeDlg" Control="Next" Event="NewDialog" Value="InstallDirDlg" Order="5" Condition="NOT Installed"/>
  <Publish Dialog="InstallDirDlg" Control="Back" Event="NewDialog" Value="WelcomeDlg" Order="5"/>{vault_steps}
</UI>"""
        xml = f"""<Wix xmlns="http://wixtoolset.org/schemas/v4/wxs" xmlns:ui="http://wixtoolset.org/schemas/v4/wxs/ui">
<Package Name="{title}" Manufacturer="Galitube Productions" Version="{msi_version}" UpgradeCode="{upgrade}" Scope="perMachine">
<MajorUpgrade AllowDowngrades="yes"/><MediaTemplate EmbedCab="yes"/>
<StandardDirectory Id="ProgramMenuFolder"/>
<Icon Id="EmeraldIcon.ico" SourceFile="{root / "assets/emerald.ico"}"/><Property Id="ARPPRODUCTICON" Value="EmeraldIcon.ico"/>
{remember("INSTALL", "InstallDir")}
{vaults}
<StandardDirectory Id="ProgramFiles64Folder"><Directory Id="INSTALL" Name="{title}">
<Component Id="App" Guid="*"><File Id="AppExe" Source="{source}" KeyPath="yes">{shortcut}</File></Component>
<Component Id="Folders" Guid="*"><RegistryKey Root="HKLM" Key="{key}"><RegistryValue Name="InstallDir" Type="string" Value="[INSTALL]" KeyPath="yes"/>{vaults_value}</RegistryKey></Component>
{scheme}</Directory></StandardDirectory>
<Feature Id="Main"><ComponentRef Id="App"/><ComponentRef Id="Folders"/>{scheme_ref}</Feature>
{ui}
</Package></Wix>"""
        manifest = stage / "installer.wxs"
        manifest.write_text(xml, encoding="utf-8")
        installer = dist / f"{binary}.msi"
        run("wix", "build", "-arch", "x64", "-ext", "WixToolset.UI.wixext", manifest, "-o", installer)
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
