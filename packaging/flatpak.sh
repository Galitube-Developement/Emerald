#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
# The binary is built outside Flatpak, so the bundle needs only the runtime. Naming the
# Platform as the SDK too spares downloading the SDK, which build-init otherwise requires.
flatpak build-init "$stage/app" dev.emerald.Vault org.freedesktop.Platform org.freedesktop.Platform 25.08
install -Dm755 target/release/emerald "$stage/app/files/bin/emerald"
for size in 48 64 128 256 512; do
  install -Dm644 "assets/emerald-$size.png" "$stage/app/files/share/icons/hicolor/${size}x${size}/apps/dev.emerald.Vault.png"
done
install -Dm644 packaging/dev.emerald.Vault.desktop "$stage/app/files/share/applications/dev.emerald.Vault.desktop"
flatpak build-finish --command=emerald --share=network --socket=wayland --socket=fallback-x11 --share=ipc --device=dri --filesystem=xdg-documents --filesystem=xdg-config/autostart:create --talk-name=org.freedesktop.Flatpak "$stage/app"
flatpak build-export "$stage/repo" "$stage/app"
mkdir -p dist
flatpak build-bundle "$stage/repo" dist/emerald.flatpak dev.emerald.Vault
