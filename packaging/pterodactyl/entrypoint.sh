#!/bin/bash
# Pterodactyl passes the egg's startup command in STARTUP, with {{VARIABLE}} placeholders.
# Without it (plain Docker), serve /home/container/vault on port SERVER_PORT or 7878.
set -euo pipefail
cd /home/container
mkdir -p vault
if [[ -n "${STARTUP:-}" ]]; then
  startup=$(echo "$STARTUP" | sed -e 's/{{/${/g' -e 's/}}/}/g')
  echo "container@emerald:~$ $startup"
  eval "exec $startup"
fi
exec emerald-server --folder /home/container/vault --listen "0.0.0.0:${SERVER_PORT:-7878}"
