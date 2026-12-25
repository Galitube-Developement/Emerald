# Emerald Server setup

Emerald Server stores your vaults as ordinary files in a folder you choose. Install the server package on a computer with persistent storage. Install Emerald Client on each device that will edit the vault.

> **Only syncing at home?** You may not need this guide. In Emerald, open **Settings › Devices › This computer is the server** on the computer you use most. Emerald then serves your vaults to your other devices on the same network while it is open, and **Add another device** shows the address and a one-time code to type on the next device. Use the standalone server below when you want to sync from anywhere, or from a machine that is always on.

## Install from a terminal (headless servers, SSH)

No desktop needed: these commands download the latest server package from GitHub, check it against the published `SHA256SUMS`, and install it. Paste each block as a whole: it stops at the first step that fails, so nothing is installed unless the download and the checksum are fine. Then continue with [step 1](#1-choose-a-server-folder-and-make-a-token) to make a token and start the server.

If the download fails with `Failed to connect to github.com port 443` or `Could not resolve host`, the computer can't reach GitHub; see [Troubleshooting the download](#troubleshooting-the-download).

### Linux (Debian, Ubuntu and derivatives, x86-64)

```sh
(
set -e
cd "$(mktemp -d)"
base=https://github.com/Galitube-Developement/Emerald/releases/latest/download
f=Emerald-Server_Linux_x64.deb
curl -fL --connect-timeout 20 --retry 2 -O "$base/$f" -O "$base/SHA256SUMS"
grep " $f\$" SHA256SUMS | sha256sum -c -
sudo apt-get install -y "./$f"
emerald-server --help
)
```

The executable is installed as `/usr/bin/emerald-server`. Update later by running the same commands again.

### Linux (other x86-64 distributions)

The Debian package holds a single self-contained executable, so you can unpack it anywhere. This needs `ar` (from binutils) and `zstd` or `xz`, and glibc 2.35 or newer (the package is built on Ubuntu 22.04):

```sh
(
set -e
cd "$(mktemp -d)"
base=https://github.com/Galitube-Developement/Emerald/releases/latest/download
f=Emerald-Server_Linux_x64.deb
curl -fL --connect-timeout 20 --retry 2 -O "$base/$f" -O "$base/SHA256SUMS"
grep " $f\$" SHA256SUMS | sha256sum -c -
ar x "$f"
tar -xf data.tar.*
sudo install -m 755 usr/bin/emerald-server /usr/local/bin/emerald-server
emerald-server --help
)
```

On other CPUs or musl-based systems (such as Alpine or a Raspberry Pi), build it from source with stable Rust instead. This also compiles the desktop client's libraries, so it takes several minutes:

```sh
cargo install --locked --git https://github.com/Galitube-Developement/Emerald --bin emerald-server
```

### macOS (Apple Silicon and Intel)

Run this over SSH or in Terminal. It picks the right package for the Mac's processor and installs `/usr/local/bin/emerald-server`:

```sh
(
set -e
cd "$(mktemp -d)"
base=https://github.com/Galitube-Developement/Emerald/releases/latest/download
case "$(uname -m)" in arm64) f=Emerald-Server_macOS_Arm64.dmg ;; *) f=Emerald-Server_macOS_Intel_x64.dmg ;; esac
curl -fL --connect-timeout 20 --retry 2 -O "$base/$f" -O "$base/SHA256SUMS"
grep " $f\$" SHA256SUMS | shasum -a 256 -c -
hdiutil attach -nobrowse -quiet -mountpoint ./dmg "$f"
sudo installer -pkg "./dmg/Emerald Server.pkg" -target /
hdiutil detach -quiet ./dmg
emerald-server --help
)
```

### Windows (including Server Core)

In an elevated PowerShell (Run as administrator). Works in Windows PowerShell 5.1 and PowerShell 7:

```powershell
& {
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
Set-Location (New-Item -ItemType Directory -Force "$env:TEMP\emerald-server")
$base = "https://github.com/Galitube-Developement/Emerald/releases/latest/download"
$f = "Emerald-Server_Windows_x64.msi"
Invoke-WebRequest "$base/$f" -OutFile $f
Invoke-WebRequest "$base/SHA256SUMS" -OutFile SHA256SUMS
$expected = ((Select-String -Path SHA256SUMS -Pattern $f -SimpleMatch).Line -split '\s+')[0]
if ((Get-FileHash $f -Algorithm SHA256).Hash -ne $expected) { throw "Checksum mismatch: do not install $f" }
Start-Process msiexec.exe -ArgumentList "/i", $f, "/qn", "/norestart" -Wait
& "$env:ProgramFiles\Emerald Server\emerald-server.exe" --help
}
```

### Troubleshooting the download

`curl: (28) Failed to connect to github.com port 443` or `Could not resolve host: github.com` means this computer can't reach GitHub at all, so nothing was downloaded. Check the connection on its own:

```sh
curl -sSI --connect-timeout 10 https://github.com | head -1
curl -4 -sSI --connect-timeout 10 https://github.com | head -1
```

- **Only the second command works:** IPv6 is broken on this network. Add `-4` to the `curl` line of the install commands.
- **Neither works:** a firewall, proxy or VPN is blocking the connection, or DNS isn't working. Try another network, or download the file from the [releases page](https://github.com/Galitube-Developement/Emerald/releases/latest) in a browser and copy it over, together with `SHA256SUMS`.
- **WSL on Windows:** WSL shares the Windows connection, and VPN clients or firewall rules often block it. Run `wsl --shutdown` in Windows, open WSL again and retry. Keep in mind that a server in WSL only runs while WSL is open and isn't reachable from other devices without extra port forwarding. On a Windows PC, the [Windows installer](#windows-including-server-core) is usually the better choice.

### Try it from your own computer over SSH

The server only listens on `127.0.0.1:7878`. Before setting up HTTPS (see [step 3](#3-connect-over-a-network)), you can reach it through an SSH tunnel. Start the server on the headless machine, then on your own computer run:

```sh
ssh -N -L 7878:127.0.0.1:7878 user@server
```

While the tunnel is open, connect Emerald Client on that computer to `http://127.0.0.1:7878`.

On a headless Linux server, [run it unattended with systemd](#run-the-server-unattended-linux-systemd) so it keeps running after you log out.

### Uninstall

- Debian/Ubuntu: `sudo apt-get remove emerald-server`
- Other Linux: `sudo rm /usr/local/bin/emerald-server`
- macOS: `sudo rm /usr/local/bin/emerald-server && sudo pkgutil --forget dev.emerald.server`
- Windows: `Get-Package "Emerald Server" | Uninstall-Package`, or **Settings › Apps**

Uninstalling leaves your vault folder and its notes in place.

## 1. Choose a server folder and make a token

Use a dedicated folder for the shared vault. Create a long random token on the server. Keep it private: anyone who has the token can read and change every file served by this server.

### Linux

Generate a 256-bit token and keep it in a shell variable:

```sh
export EMERALD_TOKEN="$(openssl rand -hex 32)"
mkdir -p "$HOME/EmeraldVault"
```

Install the Emerald Server Debian package, then start the server:

```sh
sudo apt-get install ./Emerald-Server_Linux_x64.deb
emerald-server --folder "$HOME/EmeraldVault"
```

### macOS

Open `Emerald-Server_macOS_Arm64.dmg` (or `Emerald-Server_macOS_Intel_x64.dmg` on an Intel Mac), then run the included `Emerald Server.pkg`. In Terminal:

```sh
export EMERALD_TOKEN="$(openssl rand -hex 32)"
mkdir -p "$HOME/EmeraldVault"
emerald-server --folder "$HOME/EmeraldVault"
```

The package installs the executable under `/usr/local/bin`.

### Windows

Install `Emerald-Server_Windows_x64.msi`. In PowerShell, create and retain a random token in the current session:

```powershell
$bytes = New-Object byte[] 32
$rng = [System.Security.Cryptography.RandomNumberGenerator]::Create()
$rng.GetBytes($bytes)
$env:EMERALD_TOKEN = -join ($bytes | ForEach-Object { $_.ToString("x2") })
$rng.Dispose()
New-Item -ItemType Directory -Force -Path "$env:USERPROFILE\EmeraldVault"
```

Then start the server:

```powershell
& "$env:ProgramFiles\Emerald Server\emerald-server.exe" --folder "$env:USERPROFILE\EmeraldVault"
```

The token exists only in that PowerShell session. Keep the window open while the server runs. For unattended startup, store the token in a protected service-manager secret or credential store. Do not put it in a script or share it.

## Several vaults on one server

One server can hold several vaults. The folder passed with `--folder` is laid out like this:

```text
EmeraldVault/              ← --folder
├── Vaults/
│   ├── Work/              ← vault "Work" and its subfolders
│   │   └── Projects/Plan.md
│   └── Personal/
└── (main vault files)     ← used when a client leaves "Server vault" empty
```

Clients create vaults for you: **Settings › Vaults › Import a folder…** uploads a folder from that computer into `Vaults/<name>/`, and **Connect to a server…** downloads one on another computer or creates a new one there. The server token opens all of them; other people can get access to single vaults (see below). Only Markdown notes (`.md`) sync: the server refuses other files. Emerald 2.0 clients keep using the main vault.

## 2. Connect clients on the same computer

The server listens on `127.0.0.1:7878` by default. In Emerald Client, open **Settings › Sync** (or click **Sync off** in the bottom bar), choose **Address and token**, enter `127.0.0.1:7878` (Emerald adds `http://`) and the server token, optionally a **Server vault** name, press **Test**, then **Connect**. Notes sync automatically from then on.

### Pair a device with a one-time code instead of the token

Typing a 32-character token on every device is tedious. Start the server with `--pair` to print a one-time pairing code:

```bash
emerald-server --folder "/path/to/server-vault" --pair
# Pairing code: K7QM-9XAT (works once, for 10 minutes)
```

Add `--public-url` with the address other devices use, and the server also prints a QR code that the Android app scans (**Scan QR code**) to fill in the address and code by itself:

```bash
emerald-server --folder "/path/to/server-vault" --pair --public-url https://notes.example.org
```

The QR code holds the address and the one-time code, never the token.

On the new device, open **Settings › Sync › Pair with a code**, enter the server's address and the code, and press **Pair**. Emerald receives the token from the server, lists its vaults, and you press **Connect**. A device that already syncs can make more codes at any time with **Settings › Devices › Add another device**, which also shows the code as a QR code for phones. Each code works once and expires after ten minutes; after ten wrong codes in a minute the server stops accepting codes for a minute. Pairing hands the device the server token, so it has the same access as any other client.

### Give someone else only some vaults

In **Settings › Devices**, under **Share vaults with someone else**, tick the vaults and press **Make a code**. The other person enters the code like any pairing code, but gets a token of their own: they can read and edit those vaults, and the server refuses them everything else, including the names of your other vaults and making codes. The same page lists who has access and ends it with **End access**; notes they already downloaded stay with them, and web links they made with **Share link…** keep working until you remove them. The server and the app that makes the code both need the version after 2.5; the other person's app can be older.

Devices paired with a normal code, or with the token itself, hold the server token and keep seeing every vault. To limit someone who already has it, start the server with a new token, pair your own devices again, and give them a code for their vaults. A new server token also ends everyone's access to single vaults. The list is kept in `.emerald/access.json` in the server folder; it holds hashes, not the tokens.

## 3. Connect over a network

The server binds to loopback by default, so remote devices cannot reach it directly. Put a reverse proxy with HTTPS on the server machine and forward requests to `127.0.0.1:7878`. For example, with Caddy and a DNS name pointing to the server:

```text
notes.example.org {
    reverse_proxy 127.0.0.1:7878
}
```

Allow inbound HTTPS in the host firewall and router if the server is behind NAT. Avoid exposing port 7878 directly to the public internet because the server API uses a bearer token without TLS. In each client, enter `https://notes.example.org` and the same token in **Settings › Sync**.

The client requires HTTPS for remote servers. Plain HTTP is permitted for this computer (`localhost`, `127.0.0.1`) and for addresses on a home or office network (private IPv4 ranges such as `192.168.x.x` and `10.x.x.x`, and `.local` names), so a computer can serve vaults to its neighbours; traffic there is not encrypted, so use it only on networks you trust. Give the server process write access to its vault folder and keep backups independently of sync.

### Without a domain name: Tailscale

If your devices are on a [Tailscale](https://tailscale.com) network, Tailscale can provide the HTTPS address for you. On the server machine, with the server running on `127.0.0.1:7878` and HTTPS certificates enabled for your tailnet:

```sh
tailscale serve --bg 7878
```

Tailscale prints an address such as `https://server-name.your-tailnet.ts.net`. Enter it in each client. Only devices on your tailnet can reach it.

## Run the server unattended (Linux, systemd)

Instead of keeping a terminal open, run the server as a service. Create a dedicated user and folder, and keep the token in a file only root can read:

```sh
sudo useradd --system --home /var/lib/emerald --create-home emerald
sudo install -d -m 700 /etc/emerald
printf 'EMERALD_TOKEN=%s\n' "$(openssl rand -hex 32)" | sudo tee /etc/emerald/server.env >/dev/null
sudo chmod 600 /etc/emerald/server.env
sudo cat /etc/emerald/server.env   # copy the token into each client
```

Copy `packaging/emerald-server.service` to `/etc/systemd/system/`, then:

```sh
sudo systemctl daemon-reload
sudo systemctl enable --now emerald-server
systemctl status emerald-server
```

The unit runs `/usr/bin/emerald-server --folder /var/lib/emerald/vault` (the Debian package path) as the `emerald` user. systemd reads the token file as root before starting the service, so the token never appears in the unit or on the command line. Combine it with Caddy or Tailscale above for remote devices.

## Run with Docker

Each release publishes a server image: `ghcr.io/galitube-developement/emerald-server:latest` for stable releases, plus `:beta`, `:nightly` and `:<version>` tags. It keeps the vaults in `/home/container/vault` and listens on port 7878:

```sh
mkdir -p ~/emerald-vault
printf 'EMERALD_TOKEN=%s\n' "$(openssl rand -hex 32)" > ~/emerald.env
chmod 600 ~/emerald.env
docker run -d --name emerald-server --restart unless-stopped --env-file ~/emerald.env \
  -p 127.0.0.1:7878:7878 -v ~/emerald-vault:/home/container/vault ghcr.io/galitube-developement/emerald-server:latest
```

The container runs as an unprivileged user (`container`), so make the vault folder writable for it if Docker reports permission errors. Put Caddy or Tailscale in front as described above for remote devices. `curl http://127.0.0.1:7878/health` answers `ok` when the server is up. The same image runs on Pterodactyl with the egg in `packaging/pterodactyl/`.

## Stop and restart

Stop a foreground server with Ctrl+C. Restart it using the same token and folder. Clients store their sync URL and token in the current user's application configuration. The sync data is stored as ordinary files in the chosen server folder.

## Update to a newer version

Updating replaces only the `emerald-server` program. Your vaults stay as they are in the server folder, and clients keep their connection settings. As with any change, keep a recent backup of the server folder.

**1. Check which version you have and which is newest.**

| Platform | Installed version |
|:--|:--|
| Debian / Ubuntu | `dpkg-query -W emerald-server` |
| macOS | `pkgutil --pkg-info dev.emerald.server` |
| Windows | `(Get-Package "Emerald Server").Version` |
| Any (versions after 2.1.0) | `emerald-server --version` |

The newest release is shown on the [releases page](https://github.com/Galitube-Developement/Emerald/releases/latest). From a terminal:

```sh
curl -fsSI https://github.com/Galitube-Developement/Emerald/releases/latest | grep -i '^location'
```

**2. Stop the server.** Press Ctrl+C in its terminal, or for the systemd service run `sudo systemctl stop emerald-server`. On Windows:

```powershell
Stop-Process -Name emerald-server -ErrorAction SilentlyContinue
```

**3. Install the new version** by running the same commands as for a new install in [Install from a terminal](#install-from-a-terminal-headless-servers-ssh). They always download the newest release, and each installer replaces the old version:

- Debian / Ubuntu: `apt-get` upgrades the package.
- Other Linux: `install` overwrites `/usr/local/bin/emerald-server`.
- macOS: the package installer replaces `/usr/local/bin/emerald-server`.
- Windows: the MSI upgrades the existing installation in place.
- Built from source: add `--force` to the `cargo install` command.

To install a specific version instead of the newest, replace `releases/latest/download` with `releases/download/<tag>` in the commands, for example `releases/download/v2.1.0`.

**4. Start the server again** with the same folder and token as before, or run `sudo systemctl start emerald-server`. Clients reconnect on their own within a few seconds.

**5. Update the clients.** Install the new client package over the old one on each computer, from the [releases page](https://github.com/Galitube-Developement/Emerald/releases/latest). Vaults, notes and sync settings are kept. Update the server first: newer clients need a matching server for newer features (for example, named vaults need Emerald Server 2.1 or later), while older clients keep working with a newer server.
