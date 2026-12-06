<?php

namespace Paymenter\Extensions\Servers\EmeraldSync;

use App\Attributes\ExtensionMeta;
use App\Classes\Extension\Server;
use App\Models\Service;
use Exception;
use Illuminate\Support\Facades\Crypt;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Mail;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\Facades\View;

/**
 * Rents out Emerald sync servers: one Pterodactyl server per service, each behind its own
 * HTTPS subdomain on a Caddy reverse proxy.
 *
 * The extension makes the server token itself and hands it to the egg as EMERALD_TOKEN, so it
 * never has to be read back from the server. Customers connect devices with one-time pairing
 * codes (emerald://pair links and QR codes) from the "Setup & connect" page, so the token
 * does not travel in links or email.
 */
#[ExtensionMeta(
    name: 'Emerald Sync',
    description: 'Hosted Emerald sync servers on Pterodactyl, with HTTPS subdomains and one-click pairing.',
    version: '1.0.0',
    author: 'Galitube Productions',
    url: 'https://github.com/Galitube-Developement/Emerald',
    icon: 'data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI+PHBhdGggZmlsbD0iIzEwYjk4MSIgZD0iTTEyIDIgMjEgOSAxMiAyMiAzIDl6Ii8+PC9zdmc+'
)]
class EmeraldSync extends Server
{
    // ------------------------------------------------------------ configuration

    public function getConfig($values = []): array
    {
        return [
            ['name' => 'host', 'label' => 'Pterodactyl panel URL', 'type' => 'text', 'required' => true, 'validation' => 'url', 'placeholder' => 'https://panel.example.org'],
            ['name' => 'api_key', 'label' => 'Pterodactyl application API key', 'type' => 'text', 'required' => true, 'encrypted' => true],
            ['name' => 'egg_id', 'label' => 'Emerald egg ID', 'type' => 'number', 'required' => true, 'description' => 'The ID of the imported "Emerald Sync Server" egg.'],
            ['name' => 'nest_id', 'label' => 'Nest ID of that egg', 'type' => 'number', 'required' => false, 'description' => 'Needed for Pterodactyl 1.x only. Pterodactyl 2 finds the egg by its ID.'],
            ['name' => 'client_api_key', 'label' => 'Client API key of a panel admin (optional)', 'type' => 'text', 'required' => false, 'encrypted' => true, 'description' => 'Starts a server again after it is unsuspended. The application API cannot start servers. Create it under Account › API Credentials of a root admin.'],
        ];
    }

    public function testConfig(): bool|string
    {
        try {
            $this->egg();
        } catch (Exception $e) {
            return $e->getMessage();
        }

        return true;
    }

    public function getProductConfig($values = []): array
    {
        return [
            ['name' => 'location_id', 'label' => 'Pterodactyl location ID', 'type' => 'number', 'required' => true, 'description' => 'Where servers of this product are deployed. All its nodes must sit behind the Caddy below.'],
            ['name' => 'domain', 'label' => 'Base domain', 'type' => 'text', 'required' => true, 'placeholder' => 'sync.galitube.de', 'description' => 'Each server gets s-<service id>.<base domain>. Point *.<base domain> at the Caddy host.'],
            ['name' => 'port_range', 'label' => 'Port range', 'type' => 'text', 'required' => false, 'placeholder' => '25600-25699', 'description' => 'Only allocations in these ports are used, such as your 127.0.0.1 allocations. Separate several ranges with commas. Leave empty to use any free allocation of the location.'],
            ['name' => 'upstream_host', 'label' => 'Upstream host for local allocations', 'type' => 'text', 'required' => false, 'placeholder' => '172.18.0.1', 'description' => 'Wings publishes 127.0.0.1 and 0.0.0.0 allocations on its Docker interface (docker.network.interface in config.yml). Caddy connects there. Leave empty for the Wings default, 172.18.0.1.'],
            ['name' => 'caddy_admin', 'label' => 'Caddy admin API URL', 'type' => 'text', 'required' => false, 'placeholder' => 'http://10.0.0.2:2019', 'description' => 'Reachable only from Paymenter (private network or firewall). Leave empty to hand out http://ip:port addresses, which is for testing only.'],
            ['name' => 'memory', 'label' => 'Memory (MiB)', 'type' => 'number', 'required' => true, 'default' => 256],
            ['name' => 'disk', 'label' => 'Disk (MiB)', 'type' => 'number', 'required' => true, 'default' => 2048],
            ['name' => 'cpu', 'label' => 'CPU limit (%)', 'type' => 'number', 'required' => true, 'default' => 50],
            ['name' => 'backups', 'label' => 'Backup slots', 'type' => 'number', 'required' => true, 'default' => 3],
        ];
    }

    // ------------------------------------------------------------ client area

    /**
     * The "Setup & connect" page and the Caddy on-demand TLS check.
     */
    public function boot()
    {
        View::addNamespace('emerald-sync', __DIR__ . '/views');

        Route::middleware(['web', 'auth'])->group(function () {
            Route::get('/emerald-sync/{service}', fn (Service $service) => $this->connectPage($service))->name('emerald-sync.show');
            Route::post('/emerald-sync/{service}/pair', fn (Service $service) => $this->pairResponse($service))->name('emerald-sync.pair');
        });
        // Caddy asks before it requests a certificate, so nobody can make it fetch certificates
        // for names that are not a live service.
        Route::get('/emerald-sync-ask', fn () => $this->askResponse())->name('emerald-sync.ask');
    }

    public function getActions(Service $service): array
    {
        $actions = [[
            'type' => 'button',
            'label' => 'Setup & connect',
            'url' => route('emerald-sync.show', $service),
        ]];
        $server = $this->findServer($service);
        if ($server) {
            $actions[] = [
                'type' => 'button',
                'label' => 'Server panel (backups)',
                'url' => rtrim($this->config('host'), '/') . '/server/' . $server['identifier'],
            ];
        }

        return $actions;
    }

    private function ownedService(Service $service): Service
    {
        abort_unless(auth()->check() && (int) $service->user_id === (int) auth()->id(), 404);
        abort_unless($this->property($service, 'emerald_address'), 404);

        return $service;
    }

    private function connectPage(Service $service)
    {
        $this->ownedService($service);
        $address = $this->property($service, 'emerald_address');
        $up = false;
        try {
            $up = Http::timeout(4)->get($address . '/health')->successful();
        } catch (Exception $e) {
        }

        return response()->view('emerald-sync::connect', [
            'service' => $service,
            'address' => $address,
            'token' => $this->token($service),
            'active' => $service->status === Service::STATUS_ACTIVE,
            'up' => $up,
            'pairUrl' => route('emerald-sync.pair', $service),
            'qrcodeJs' => file_get_contents(__DIR__ . '/assets/qrcode.js'),
        ])->header('Cache-Control', 'no-store')->header('Referrer-Policy', 'no-referrer');
    }

    /**
     * A fresh one-time pairing code from the customer's server (valid 10 minutes), with the
     * emerald:// link that fills it into the app.
     */
    private function pairResponse(Service $service)
    {
        $this->ownedService($service);
        abort_unless($service->status === Service::STATUS_ACTIVE, 409, 'The server is not active.');
        $address = $this->property($service, 'emerald_address');
        $response = Http::timeout(8)->withToken($this->token($service))->withoutRedirecting()->post($address . '/pair');
        if (!$response->successful()) {
            return response()->json(['error' => 'Your server did not answer. It may still be starting; try again in a minute.'], 502);
        }
        $code = trim($response->body());

        return response()->json([
            'code' => $code,
            'link' => 'emerald://pair?' . http_build_query(['server' => $address, 'code' => $code]),
        ])->header('Cache-Control', 'no-store');
    }

    private function askResponse()
    {
        $domain = strtolower((string) request()->query('domain'));
        if (!preg_match('/^s-(\d+)\./', $domain, $m)) {
            abort(404);
        }
        $service = Service::find((int) $m[1]);
        $ok = $service
            && in_array($service->status, [Service::STATUS_ACTIVE, Service::STATUS_SUSPENDED], true)
            && $this->property($service, 'emerald_address') === 'https://' . $domain;

        return response('', $ok ? 200 : 404);
    }

    // ------------------------------------------------------------ lifecycle

    public function createServer(Service $service, $settings, $properties)
    {
        $settings = array_merge($settings, $properties);
        $server = $this->findServer($service);
        if ($server && $service->properties()->where('key', 'emerald_address')->exists()) {
            throw new Exception('Server already exists');
        }

        if ($server) {
            // An earlier attempt made the server but failed afterwards (for example Caddy was
            // unreachable). Finish that server instead of making a second one.
            $token = $server['container']['environment']['EMERALD_TOKEN'] ?? '';
            if (strlen($token) < 32) {
                throw new Exception('Server exists but its token cannot be read; delete it in Pterodactyl and retry');
            }
        } else {
            $token = bin2hex(random_bytes(32));
            $server = $this->createPanelServer($service, $settings, $token);
        }

        $allocation = $this->allocation($server['id']);
        $upstream = $this->upstreamHost($allocation['ip'], $settings['upstream_host'] ?? '') . ':' . $allocation['port'];
        $hostname = 's-' . $service->id . '.' . strtolower(trim($settings['domain'], ". \t"));

        if (!empty($settings['caddy_admin'])) {
            $this->caddyRoute($settings['caddy_admin'], $service, $hostname, $upstream);
            $address = 'https://' . $hostname;
        } else {
            $address = 'http://' . ($allocation['alias'] ?: $allocation['ip']) . ':' . $allocation['port'];
        }

        $this->setProperty($service, 'emerald_token', 'Emerald server token', Crypt::encryptString($token));
        $this->setProperty($service, 'emerald_address', 'Emerald server address', $address);
        $this->setProperty($service, 'emerald_upstream', 'Emerald upstream', $upstream);

        $this->sendWelcome($service, $address);

        return [
            'server' => $server['id'],
            'address' => $address,
            'link' => rtrim($this->config('host'), '/') . '/server/' . $server['identifier'],
        ];
    }

    /** The Pterodactyl server for a new service, owned by the customer's panel account. */
    private function createPanelServer(Service $service, array $settings, string $token): array
    {
        $user = $this->panelUser($service);
        $egg = $this->egg();

        return $this->request('/api/application/servers', 'post', [
            'name' => 'Emerald Sync #' . $service->id,
            'external_id' => (string) $service->id,
            'user' => $user,
            'egg' => (int) $this->config('egg_id'),
            'docker_image' => $egg['attributes']['docker_image'],
            'startup' => $egg['attributes']['startup'],
            'environment' => ['EMERALD_TOKEN' => $token],
            'limits' => [
                'memory' => (int) $settings['memory'],
                'swap' => 0,
                'disk' => (int) $settings['disk'],
                'io' => 500,
                'cpu' => (int) $settings['cpu'],
            ],
            'feature_limits' => ['databases' => 0, 'allocations' => 1, 'backups' => (int) $settings['backups']],
            'deploy' => ['locations' => [(int) $settings['location_id']], 'dedicated_ip' => false, 'port_range' => $this->portRange($settings['port_range'] ?? '')],
            'start_on_completion' => true,
        ])['attributes'];
    }

    public function suspendServer(Service $service, $settings, $properties)
    {
        $server = $this->findServer($service, true);
        $this->request('/api/application/servers/' . $server['id'] . '/suspend', 'post');

        return true;
    }

    public function unsuspendServer(Service $service, $settings, $properties)
    {
        $server = $this->findServer($service, true);
        $this->request('/api/application/servers/' . $server['id'] . '/unsuspend', 'post');
        $this->startServer($server['identifier']);

        return true;
    }

    /** Power on through the client API, if a client key is set. Unsuspending succeeds either way. */
    private function startServer(string $identifier): void
    {
        if (!$this->config('client_api_key')) {
            return;
        }
        $url = rtrim($this->config('host'), '/') . '/api/client/servers/' . rawurlencode($identifier) . '/power';
        // Wings may still be applying the unsuspend, so try a few times.
        for ($attempt = 1; $attempt <= 3; $attempt++) {
            $response = Http::withToken($this->config('client_api_key'))->acceptJson()->timeout(15)->withoutRedirecting()
                ->post($url, ['signal' => 'start']);
            if ($response->successful()) {
                return;
            }
            sleep(2);
        }
        report(new Exception('Emerald Sync: could not start server ' . $identifier . ': HTTP ' . $response->status()));
    }

    public function terminateServer(Service $service, $settings, $properties)
    {
        $settings = array_merge($settings, $properties);
        if (!empty($settings['caddy_admin'])) {
            // A route that is already gone is fine.
            Http::timeout(10)->delete(rtrim($settings['caddy_admin'], '/') . '/id/' . $this->caddyId($service));
        }
        $server = $this->findServer($service);
        if ($server) {
            $this->request('/api/application/servers/' . $server['id'], 'delete');
        }
        $service->properties()->whereIn('key', ['emerald_token', 'emerald_address', 'emerald_upstream'])->delete();

        return true;
    }

    public function upgradeServer(Service $service, $settings, $properties)
    {
        $settings = array_merge($settings, $properties);
        $server = $this->findServer($service, true);
        $this->request('/api/application/servers/' . $server['id'] . '/build', 'patch', [
            'allocation' => $server['allocation'],
            'memory' => (int) $settings['memory'],
            'swap' => 0,
            'disk' => (int) $settings['disk'],
            'io' => 500,
            'cpu' => (int) $settings['cpu'],
            'feature_limits' => ['databases' => 0, 'allocations' => 1, 'backups' => (int) $settings['backups']],
        ]);

        return true;
    }

    // ------------------------------------------------------------ helpers

    public function request($url, $method = 'get', $data = []): array
    {
        $client = Http::withToken($this->config('api_key'))
            ->acceptJson()
            ->timeout(30)
            ->withoutRedirecting();
        $url = rtrim($this->config('host'), '/') . $url;
        // An empty $data on GET becomes Guzzle's "query" option, which replaces the query
        // string in $url, so ?include= and ?filter[email]= would be lost.
        $response = $data === [] ? $client->$method($url) : $client->$method($url, $data);
        if (!$response->successful()) {
            $detail = $response->json('errors.0.detail') ?? ('HTTP ' . $response->status());
            throw new Exception('Pterodactyl: ' . $detail);
        }

        return $response->json() ?? [];
    }

    /** The Emerald egg. Pterodactyl 2 serves eggs by ID, 1.x only under their nest. */
    private function egg(): array
    {
        $response = Http::withToken($this->config('api_key'))->acceptJson()->timeout(30)->withoutRedirecting()
            ->get(rtrim($this->config('host'), '/') . '/api/application/eggs/' . (int) $this->config('egg_id'));
        if ($response->successful()) {
            return $response->json() ?? [];
        }
        if ($response->status() !== 404 || !$this->config('nest_id')) {
            throw new Exception('Pterodactyl: ' . ($response->json('errors.0.detail') ?? ('HTTP ' . $response->status())));
        }

        return $this->request('/api/application/nests/' . (int) $this->config('nest_id') . '/eggs/' . (int) $this->config('egg_id'));
    }

    /**
     * Where Caddy reaches an allocation. Wings does not bind 127.0.0.1 or 0.0.0.0 allocations
     * to those addresses but to its Docker interface, 172.18.0.1 unless configured otherwise.
     */
    private function upstreamHost(string $ip, ?string $override): string
    {
        if (!in_array($ip, ['127.0.0.1', '0.0.0.0', '::', '::1'], true)) {
            return $ip;
        }
        $override = trim((string) $override);

        return $override !== '' ? $override : '172.18.0.1';
    }

    /** "25600-25699, 25800" as Pterodactyl's deploy.port_range list. */
    private function portRange(?string $value): array
    {
        $ranges = array_values(array_filter(array_map('trim', explode(',', (string) $value)), 'strlen'));
        foreach ($ranges as $range) {
            if (!preg_match('/^\d{1,5}(-\d{1,5})?$/', $range)) {
                throw new Exception('Invalid port range: ' . $range);
            }
        }

        return $ranges;
    }

    /** The Pterodactyl server of a service, found by its external ID. */
    private function findServer(Service $service, bool $fail = false): ?array
    {
        $response = Http::withToken($this->config('api_key'))->acceptJson()->timeout(30)
            ->get(rtrim($this->config('host'), '/') . '/api/application/servers/external/' . $service->id);
        if ($response->successful()) {
            return $response->json('attributes');
        }
        if ($fail) {
            throw new Exception('Server not found');
        }

        return null;
    }

    private function allocation(int $serverId): array
    {
        $server = $this->request('/api/application/servers/' . $serverId . '?include=allocations');
        foreach ($server['attributes']['relationships']['allocations']['data'] ?? [] as $a) {
            if ($a['attributes']['id'] === $server['attributes']['allocation']) {
                return $a['attributes'];
            }
        }
        throw new Exception('The new server has no allocation');
    }

    /** The customer's panel account (for backups), made on first order. */
    private function panelUser(Service $service): int
    {
        $user = $service->user;
        $found = $this->request('/api/application/users?' . http_build_query(['filter[email]' => $user->email]));
        // The filter matches parts of addresses, so pick the exact one.
        foreach ($found['data'] ?? [] as $candidate) {
            if (strcasecmp($candidate['attributes']['email'] ?? '', $user->email) === 0) {
                return $candidate['attributes']['id'];
            }
        }

        return $this->request('/api/application/users', 'post', [
            'email' => $user->email,
            'username' => preg_replace('/[^a-z0-9_.-]/', '', strtolower(strtok($user->email, '@'))) . '_' . random_int(100, 999),
            'first_name' => $user->first_name ?: 'Emerald',
            'last_name' => $user->last_name ?: 'User',
        ])['attributes']['id'];
    }

    private function caddyId(Service $service): string
    {
        return 'emerald-s-' . $service->id;
    }

    private function caddyRoute(string $admin, Service $service, string $hostname, string $upstream): void
    {
        $admin = rtrim($admin, '/');
        Http::timeout(10)->delete($admin . '/id/' . $this->caddyId($service));
        // Insert at the front: the config ends with a catch-all route that answers unknown
        // host names with 404, and routes after it would never match.
        $response = Http::timeout(10)->asJson()->put($admin . '/config/apps/http/servers/emerald/routes/0', [
            '@id' => $this->caddyId($service),
            'match' => [['host' => [$hostname]]],
            'handle' => [[
                'handler' => 'reverse_proxy',
                'upstreams' => [['dial' => $upstream]],
                // Long polls on /changes wait about 25 seconds.
                'transport' => ['protocol' => 'http', 'read_timeout' => '60s'],
            ]],
            'terminal' => true,
        ]);
        if (!$response->successful()) {
            throw new Exception('Caddy did not accept the route: HTTP ' . $response->status());
        }
    }

    private function property(Service $service, string $key): ?string
    {
        return $service->properties()->where('key', $key)->value('value');
    }

    private function setProperty(Service $service, string $key, string $name, string $value): void
    {
        $service->properties()->updateOrCreate(['key' => $key], ['name' => $name, 'value' => $value]);
    }

    private function token(Service $service): string
    {
        return Crypt::decryptString($this->property($service, 'emerald_token'));
    }

    /** The welcome email: the address and where to connect. Never the token. */
    private function sendWelcome(Service $service, string $address): void
    {
        try {
            $url = route('emerald-sync.show', $service);
            Mail::send('emerald-sync::mail', ['service' => $service, 'address' => $address, 'url' => $url], function ($m) use ($service) {
                $m->to($service->user->email)->subject('Your Emerald sync server is ready');
            });
        } catch (Exception $e) {
            // A mail problem must not undo a server that was made; the page has everything.
            report($e);
        }
    }
}
