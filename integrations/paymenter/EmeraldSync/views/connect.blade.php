<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="csrf-token" content="{{ csrf_token() }}">
<meta name="robots" content="noindex">
<title>Emerald sync server #{{ $service->id }}</title>
<style>
  :root { color-scheme: light dark; --accent: #10b981; --muted: #6b7280; --line: #d1d5db55; }
  body { font: 15px/1.5 system-ui, sans-serif; max-width: 720px; margin: 32px auto; padding: 0 20px; }
  h1 { font-size: 22px; margin-bottom: 4px; }
  h2 { font-size: 17px; margin: 28px 0 6px; }
  .muted { color: var(--muted); }
  .card { border: 1px solid var(--line); border-radius: 10px; padding: 16px 18px; margin-top: 10px; }
  .row { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
  code, .mono { font-family: ui-monospace, monospace; }
  .value { padding: 6px 10px; border: 1px solid var(--line); border-radius: 6px; word-break: break-all; flex: 1; min-width: 200px; }
  button, .button { font: inherit; padding: 7px 14px; border-radius: 6px; border: 1px solid var(--line); background: transparent; color: inherit; cursor: pointer; text-decoration: none; display: inline-block; }
  .primary { background: var(--accent); border-color: var(--accent); color: #04130d; font-weight: 600; }
  .status { display: inline-block; padding: 2px 10px; border-radius: 99px; font-size: 13px; }
  .ok { background: #10b98122; color: var(--accent); }
  .bad { background: #ef444422; color: #ef4444; }
  .code { font-size: 28px; letter-spacing: 3px; font-weight: 600; }
  #qr svg { width: 200px; height: 200px; background: #fff; border-radius: 8px; }
  #pairing { display: none; gap: 24px; margin-top: 14px; }
  details summary { cursor: pointer; }
</style>
</head>
<body>
<p><a href="{{ url('/') }}" class="muted">← Back to the shop</a></p>
<h1>Your Emerald sync server</h1>
<p>
  @if (!$active)
    <span class="status bad">Not active</span> <span class="muted">Renew or unsuspend the service to use it again.</span>
  @elseif ($up)
    <span class="status ok">Running</span>
  @else
    <span class="status bad">Starting or unreachable</span> <span class="muted">A new server needs a few minutes. Reload this page shortly.</span>
  @endif
</p>

<h2>1. Install Emerald</h2>
<p class="muted">Get the desktop app for Windows, macOS or Linux from the
  <a href="https://github.com/Galitube-Developement/Emerald/releases/latest">download page</a>. Do this on every computer you want to keep in sync.</p>

<h2>2. Connect a device</h2>
<div class="card">
  <p>Each device gets its own one-time pairing code. It works once, for 10 minutes.</p>
  <button id="get-code" class="primary" @disabled(!$active)>Connect a device</button>
  <span id="error" style="color:#ef4444"></span>
  <div id="pairing" class="row">
    <div>
      <p class="muted" style="margin:0">Pairing code</p>
      <p id="code" class="code mono" style="margin:4px 0 12px"></p>
      <p><a id="open" class="button primary" href="#">Open in Emerald</a></p>
      <p class="muted" style="max-width:340px">Nothing happens? In Emerald, open Settings › Sync › Pair with a code, then enter the server address below and this code.</p>
    </div>
    <div>
      <div id="qr"></div>
      <p class="muted" style="margin:4px 0 0">Scan with the Emerald phone app.</p>
    </div>
  </div>
</div>

<h2>Server address</h2>
<div class="row">
  <span class="value mono" id="address">{{ $address }}</span>
  <button data-copy="address">Copy</button>
</div>

<h2>Advanced</h2>
<details class="card">
  <summary>Show the server token</summary>
  <p class="muted">Only needed for Settings › Sync › Address and token, or for scripts and AI agents (<code>EMERALD_SERVER</code> and <code>EMERALD_TOKEN</code>). Anyone with the token can read and change your notes. Keep it secret and never paste it into a chat.</p>
  <div class="row">
    <span class="value mono" id="token">{{ $token }}</span>
    <button data-copy="token">Copy</button>
  </div>
</details>

<script>{!! $qrcodeJs !!}</script>
<script>
  document.querySelectorAll('[data-copy]').forEach(function (b) {
    b.addEventListener('click', function () {
      navigator.clipboard.writeText(document.getElementById(b.dataset.copy).textContent.trim());
      b.textContent = 'Copied';
      setTimeout(function () { b.textContent = 'Copy'; }, 1500);
    });
  });
  document.getElementById('get-code').addEventListener('click', async function () {
    var btn = this, err = document.getElementById('error');
    btn.disabled = true; err.textContent = '';
    try {
      var r = await fetch(@json($pairUrl), {
        method: 'POST',
        headers: { 'X-CSRF-TOKEN': document.querySelector('meta[name=csrf-token]').content, 'Accept': 'application/json' },
        credentials: 'same-origin'
      });
      var data = await r.json();
      if (!r.ok) throw new Error(data.error || data.message || 'Could not get a code.');
      document.getElementById('code').textContent = data.code;
      document.getElementById('open').href = data.link;
      var qr = qrcode(0, 'M');
      qr.addData(data.link);
      qr.make();
      document.getElementById('qr').innerHTML = qr.createSvgTag({ cellSize: 4, margin: 4, scalable: true });
      document.getElementById('pairing').style.display = 'flex';
      btn.textContent = 'Another device';
    } catch (e) {
      err.textContent = e.message;
    }
    btn.disabled = false;
  });
</script>
</body>
</html>
