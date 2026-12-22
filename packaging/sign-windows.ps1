param([Parameter(Mandatory = $true)][string]$Path)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (-not $env:WINDOWS_SIGNING_THUMBPRINT -or -not $env:WINDOWS_SIGNING_TIMESTAMP_URL) {
    throw 'Windows signing requires a thumbprint and an RFC3161 timestamp URL.'
}
$tool = Get-Command signtool.exe -ErrorAction SilentlyContinue
if ($tool) { $signTool = $tool.Source } else {
    $sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
    $versions = Get-ChildItem -LiteralPath $sdk -Directory | Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } | Sort-Object { [version]$_.Name } -Descending
    $signTool = $versions | ForEach-Object { Join-Path $_.FullName 'x64/signtool.exe' } | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (-not $signTool) { throw 'SignTool is missing. Install the Windows SDK on the runner.' }
}
$target = (Resolve-Path -LiteralPath $Path).Path
& $signTool sign /sha1 $env:WINDOWS_SIGNING_THUMBPRINT /s My /fd SHA256 /tr $env:WINDOWS_SIGNING_TIMESTAMP_URL /td SHA256 $target
if ($LASTEXITCODE -ne 0) { throw "SignTool sign failed (exit $LASTEXITCODE)." }
& $signTool verify /pa /all /v $target
if ($LASTEXITCODE -ne 0) { throw "SignTool verify failed (exit $LASTEXITCODE)." }
