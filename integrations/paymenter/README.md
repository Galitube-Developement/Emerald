# Hosted Emerald sync servers with Paymenter and Pterodactyl

This folder holds what a shop needs to rent out Emerald sync servers. A customer orders a plan, and a few minutes later has their own server at `https://s-<service id>.<your domain>`. They connect each device with a one-time pairing link or QR code from the shop. Emerald links to the shop from **Settings › Hosted Sync**.

```
Emerald app ── Rent a server… ──▶ Paymenter shop ── EmeraldSync extension ──▶ Pterodactyl (egg)
     ▲                                  │                                  │
     └──── emerald://pair link / QR ◀───┘          Caddy (HTTPS, s-12.sync.example.org) ──▶ server port
```

## How it works

1. **On order**, the extension:
   - generates a random 64-character token
   - creates a Pterodactyl server from the Emerald egg, with `EMERALD_TOKEN` set to that token
   - adds a route for `s-<id>.<domain>` to Caddy
   - saves the address and the encrypted token on the service
   - sends a welcome email with the address and a link to the setup page. The email never contains the token.
2. **The setup page** is linked from the service as *Setup & connect*, at `/emerald-sync/<service>`. On it the customer:
   - presses *Connect a device*. The extension calls the server's `POST /pair` with the token, and the page shows the one-time code (valid for 10 minutes), an *Open in Emerald* button (`emerald://pair?server=…&code=…`) and a QR code for phones.
   - can reveal the token under *Advanced*, for manual setup or AI agents.
3. **In the app**, the link fills in Settings › Sync. The user presses *Pair* and *Connect*. A link never connects on its own.
4. **Suspend, unsuspend, terminate and upgrade** map to Pterodactyl. Terminate also removes the Caddy route.

## Install

### 1. The egg

In Pterodactyl, open **Admin › Nests**, create a nest such as "Emerald", and choose **Import Egg** with [`packaging/pterodactyl/egg-emerald-sync.json`](../../packaging/pterodactyl/egg-emerald-sync.json). Note the egg ID, and on Pterodactyl 1.x also the nest ID. New servers use the egg's first Docker image, so put the tag you want (such as `:nightly` for testing) first.

The egg runs `ghcr.io/galitube-developement/emerald-server`. Each release publishes `:latest` (stable), `:beta`, `:nightly` and `:<version>` tags. You can build the image yourself instead, see [`packaging/pterodactyl/Dockerfile`](../../packaging/pterodactyl/Dockerfile).

Create the allocations for these servers on `127.0.0.1`, or firewall their port range from the internet. Clients should only reach servers through Caddy, so traffic stays encrypted. If the node also has public allocations, set the product's **Port range** to the `127.0.0.1` ports, or new servers may get a public port.

Wings publishes `127.0.0.1` allocations on its Docker interface (`docker.network.interface` in `/etc/pterodactyl/config.yml`, by default `172.18.0.1`), not on loopback. Caddy connects there. If you changed that interface, enter it as the product's **Upstream host**. Other containers on the node can reach that address too, so the server token is what protects each server.

### 2. Caddy on each node

Every server gets its own HTTPS name, and Caddy gets certificates for those names on demand.

1. Point a wildcard DNS record at the node, for example `*.sync.galitube.de A <node IP>`. With several nodes, give each location its own base domain, such as `*.de1.sync.galitube.de`, and its own product.
2. Install Caddy 2.8 or later and start it with [`caddy/emerald-proxy.json`](caddy/emerald-proxy.json):
   ```bash
   caddy run --resume --config emerald-proxy.json
   ```
   `--resume` keeps the routes the extension adds when Caddy restarts. Before you start Caddy, edit two values in the file:
   - `admin.listen` and `origins`: a private address that **only Paymenter** can reach, over a private network, WireGuard or Tailscale, or with a firewall rule. The admin API has no password.
   - `endpoint`: your shop's `/emerald-sync-ask` URL. Caddy asks it before it requests a certificate, so it only gets certificates for live services.

Both Caddy configs end with a catch-all route, `emerald-unknown-host`, that answers names without a server with 404. The extension puts each new route in front of it. If your Caddy was set up before that route existed, `--resume` keeps the old config, so add it once:

```bash
curl -X POST -H 'Content-Type: application/json' http://127.0.0.1:2019/config/apps/http/servers/emerald/routes \
  -d '{"@id":"emerald-unknown-host","handle":[{"handler":"static_response","status_code":404,"body":"Unknown Emerald server"}]}'
```

#### Caddy behind nginx

If nginx or another web server already holds ports 80 and 443 on the node, let nginx handle HTTPS and Caddy only route:

1. Get a wildcard certificate for `*.sync.galitube.de`. It needs a DNS challenge, for example with certbot and `python3-certbot-dns-cloudflare`:
   ```bash
   certbot certonly --dns-cloudflare --dns-cloudflare-credentials /root/.secrets/cloudflare.ini -d '*.sync.galitube.de' --cert-name sync.galitube.de
   ```
   The credentials file holds a Cloudflare API token with *Zone › DNS › Edit* for the zone. Make it readable only by root (`chmod 600`).
2. Add [`nginx/emerald-sync.conf`](nginx/emerald-sync.conf) as an nginx site, with your base domain in place of `sync.example.org`, then run `nginx -t` and reload nginx.
3. Start Caddy with [`caddy/emerald-proxy-behind-nginx.json`](caddy/emerald-proxy-behind-nginx.json) instead. It serves plain HTTP on `127.0.0.1:8880` and gets no certificates, so it doesn't need the `/emerald-sync-ask` endpoint. Its admin API is on `127.0.0.1:2019`, which suits a shop on the same host. Otherwise, move it to a private address as described above.

### 3. The Paymenter extension

1. Copy `EmeraldSync/` to `extensions/Servers/EmeraldSync/` in your Paymenter install, then clear the caches:
   ```bash
   php artisan optimize:clear
   ```
2. Under **Admin › Extensions › Servers**, add *Emerald Sync* and enter:
   - the panel URL
   - an application API key with read and write access to servers, users, nests, nodes, locations and allocations
   - the egg ID, and on Pterodactyl 1.x the nest ID
   - optionally, a client API key of a root admin (**Account › API Credentials**). With it, a server starts again by itself after it is unsuspended. The application API can't start servers.
   
   Then use **Test**.
3. Create a category with the slug `emerald-sync`. The app's *Rent a server…* button opens `https://shop.galitube.de/products/emerald-sync`. Add one product per plan, set its server to *Emerald Sync*, and fill in:
   - location ID
   - base domain
   - port range, if the location also has public allocations
   - Caddy admin URL
   - memory, disk, CPU and backup slots

   About 256 MiB of memory and 50% CPU is plenty for one user. Disk is the real limit.
4. To back the "daily backups" promise in the app, add a backup schedule to each server, or have the customer do it in the panel (*Server panel (backups)* on the service page).

## Test order checklist

- [ ] Order a plan as a test customer. A server named `Emerald Sync #<id>` appears in Pterodactyl and logs `Emerald server listening on`.
- [ ] `https://s-<id>.<domain>/health` answers `ok` with a valid certificate.
- [ ] The welcome email arrives with the address and setup link, and without the token.
- [ ] *Setup & connect*: the status shows *Running*. *Connect a device* shows a code, a QR code and *Open in Emerald*.
- [ ] *Open in Emerald* opens the app with the server and code filled in. *Pair*, then *Connect*, syncs a note.
- [ ] Suspend the service: the server stops and the page shows *Not active*. Unsuspend it: it runs again.
- [ ] Terminate the service: the server and the Caddy route are gone.
- [ ] Another customer opening `/emerald-sync/<id>` gets a 404.

## Notes

- Paymenter loads the extension's routes from `boot()`. If your install caches routes (`php artisan route:cache`), clear the cache after you install or update the extension.
- The `emerald://` link format is described in the main [README](../../README.md#links-that-connect-a-server).
