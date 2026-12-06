# Starting message for a local Claude Code session: test Hosted Sync on hosting.galitube.de

Copy everything below the line into a new Claude Code session on your PC. Open the session in your Emerald repo, with the branch `claude/cool-curie-a9p3p2` or `premade` checked out.

---

We are testing the new "Hosted Sync" feature of Emerald on my real shop and panel. Everything for the shop (Paymenter v1.x, shop.galitube.de) and for Pterodactyl runs on the SSH host `hosting.galitube.de`, which is in my local SSH config. Background reading in the repo: `integrations/paymenter/README.md`, `packaging/pterodactyl/`, `integrations/paymenter/caddy/emerald-proxy.json`.

Already done:
- Nightly `v2.4.0-nightly.43` is published.
- The image `ghcr.io/galitube-developement/emerald-server:nightly` is public.

Rules:
- Start with read-only commands only.
- Make a backup before every change, and ask me before every change.
- Secrets (API keys, tokens) never go into the chat. I enter them in web forms myself, or they go into files on the server.

Steps:
1. **SSH check:** run `ssh -G hosting.galitube.de`, then `ssh hosting.galitube.de 'hostname; whoami'`.
2. **Survey, read-only.** Find out:
   - Paymenter: the path (look for `artisan` under `/var/www`), the version, the PHP version, the web user, and whether a queue worker runs (systemd service or supervisor).
   - Pterodactyl: where the panel and Wings run, and the node's free allocations.
   - What is listening on ports 80 and 443 (`ss -tlnp`), and whether Caddy is installed.
   - Whether `galitube.de` is on Cloudflare (`dig NS galitube.de`).
   If nginx or Apache already holds ports 80 and 443, STOP and suggest options before touching anything. Caddy can't bind those ports then. One option is to let the existing web server proxy `*.sync.galitube.de` with a wildcard certificate. That needs an "nginx mode" in `integrations/paymenter/EmeraldSync/EmeraldSync.php`.
3. **Backup:** a `mysqldump` of the Paymenter database (credentials from its `.env`), plus tarballs of `extensions/Servers/` and `.env`, all into `~/emerald-sync-backup/`.
4. **DNS and Caddy:**
   - DNS: a record `*.sync.galitube.de` pointing at the node's IP. On Cloudflare it must be "DNS only", not proxied.
   - Caddy: install Caddy 2.8 or later from the official apt repository, then copy `integrations/paymenter/caddy/emerald-proxy.json` to the host. Set `admin.listen` and `origins` to `127.0.0.1:2019` (Paymenter is on the same host), and set `endpoint` to `https://shop.galitube.de/emerald-sync-ask`.
   - Run it as a systemd service with `caddy run --resume --config <file>`, then check `curl 127.0.0.1:2019/config/`.
5. **Pterodactyl (I do this in the panel, you guide me):**
   - Create a nest "Emerald" and import `packaging/pterodactyl/egg-emerald-sync.json` into it. Set the image to `:nightly`.
   - Add allocations on `127.0.0.1`, ports 25600-25610.
   - Create an application API key with read/write access to servers, users, nests, nodes, locations and allocations.
   - I tell you the nest, egg and location IDs.
6. **Extension:**
   - Copy `integrations/paymenter/EmeraldSync/` to `<paymenter>/extensions/Servers/EmeraldSync/`, owned by the web user.
   - Run `php artisan optimize:clear` as the web user.
   - Check: `curl -s -o /dev/null -w '%{http_code}' 'https://shop.galitube.de/emerald-sync-ask?domain=x'` must return 404.
7. **Paymenter (I do this in the admin, you guide me):**
   - Create a server "Emerald Sync" with the panel URL, the API key, the egg ID and the nest ID, then press Test.
   - Create a category with the slug `emerald-sync`.
   - Create a hidden product "Emerald Sync (test)" with: location ID, domain `sync.galitube.de`, Caddy admin `http://127.0.0.1:2019`, 256 MiB, 2048 MiB disk, 50% CPU, 3 backups. Price €0 or a 100% coupon.
8. **Test order:** you watch `storage/logs/laravel.log`, the queue and `journalctl -u caddy`. I place the order. Then work through the checklist in `integrations/paymenter/README.md`:
   - `https://s-<id>.sync.galitube.de/health` returns `ok` with a valid certificate.
   - The welcome email contains no token.
   - The setup page shows a pairing code and a QR code.
   - With the nightly client installed (`Emerald-Client_Windows_x64.msi`): Open in Emerald, then Pair, then Connect, and a note syncs.
   - Suspend, unsuspend and terminate the test service.
9. **Fixes:** fix bugs on branch `claude/cool-curie-a9p3p2`, merge into `premade`, then copy the extension to the server again.
10. **Rollback, if needed:** delete `extensions/Servers/EmeraldSync`, restore the database dump, `systemctl disable --now caddy`, and remove the DNS record.
