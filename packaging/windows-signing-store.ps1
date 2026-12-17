param([ValidateSet('prepare', 'cleanup')][string]$Mode = 'prepare')
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$state = Join-Path $env:RUNNER_TEMP 'emerald-imported-certificate.json'
if ($Mode -eq 'cleanup') {
    if (Test-Path -LiteralPath $state) {
        $thumbprints = @(Get-Content -LiteralPath $state -Raw | ConvertFrom-Json)
        foreach ($thumbprint in $thumbprints) {
            if ($thumbprint -notmatch '^[a-fA-F0-9]{40}$') { throw 'Invalid temporary certificate state.' }
            $certificate = "Cert:\CurrentUser\My\$thumbprint"
            if (Test-Path -LiteralPath $certificate) { Remove-Item -LiteralPath $certificate -DeleteKey }
        }
        Remove-Item -LiteralPath $state
    }
    exit 0
}
# A provider/HSM can instead make the certificate/private key available in CurrentUser\My.
if ($env:WINDOWS_SIGNING_PFX_BASE64) {
    if (-not $env:WINDOWS_SIGNING_PFX_PASSWORD) { throw 'PFX signing password is missing.' }
    $pfx = Join-Path $env:RUNNER_TEMP 'emerald-signing.pfx'
    $existing = @(Get-ChildItem Cert:\CurrentUser\My | ForEach-Object Thumbprint)
    try {
        [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:WINDOWS_SIGNING_PFX_BASE64))
        $password = ConvertTo-SecureString $env:WINDOWS_SIGNING_PFX_PASSWORD -AsPlainText -Force
        # No -Exportable: the imported private key need not be exported again.
        $certificates = @(Import-PfxCertificate -FilePath $pfx -CertStoreLocation Cert:\CurrentUser\My -Password $password)
        $added = @($certificates | Where-Object { $_.Thumbprint -notin $existing } | ForEach-Object Thumbprint)
        ConvertTo-Json -InputObject $added -Compress | Set-Content -LiteralPath $state
        $signers = @($certificates | Where-Object { $_.HasPrivateKey -and @($_.EnhancedKeyUsageList | Where-Object { [string]$_.ObjectId -eq '1.3.6.1.5.5.7.3.3' }).Count -gt 0 })
        if ($signers.Count -ne 1) { throw 'The PFX must contain exactly one code-signing certificate with a private key.' }
        "WINDOWS_SIGNING_THUMBPRINT=$($signers[0].Thumbprint)" | Out-File -FilePath $env:GITHUB_ENV -Encoding utf8 -Append
    } finally {
        if (Test-Path -LiteralPath $pfx) { Remove-Item -LiteralPath $pfx -Force }
    }
} elseif (-not $env:WINDOWS_SIGNING_THUMBPRINT) {
    throw 'Windows signing was enabled without a PFX or provisioned certificate thumbprint.'
}
