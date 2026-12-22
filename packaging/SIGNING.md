# Optional release signing

Signing and notarization are **disabled by default**. No certificates were purchased, no paid services were enabled, and no credentials are stored here. Existing releases are not changed by this integration. A successful unsigned build must not be described as signed or notarized.

## What the workflow does

`packages.yml` keeps the existing Windows, Linux, Apple Silicon and Intel build matrix, Android job, release channels and asset filenames. With no opt-in variables, native installers are built as before without any signing credentials or signing-service requests. `SIGNING.json` records per-platform results after successful packaging. The release creates `SHA256SUMS` from the final installer bytes and that report, then checks the manifest before uploading.

Opting in without the required configuration fails the affected build. Once enabled, signing, verification, notarization or stapling failures stop the build; the workflow never silently publishes an unsigned replacement for an intended signed build. Repository variables/secrets are not changed by this PR.

## Windows: EXE payloads and MSI installers

Both `emerald.exe` and `emerald-server.exe` are signed **before** WiX embeds them in their respective MSI. Each completed MSI is then signed. Every operation uses SHA-256, an RFC 3161 timestamp, and `signtool verify /pa /all /v`; nonzero SignTool exits, including warnings, fail the build. The current distribution uses MSI, not a separate EXE bootstrap installer. Any future bootstrapper/helper must also be signed before distribution.

Requirements:

- A publicly trusted code-signing certificate for the actual publisher, with its private key accessible to the signing runner. An ordinary TLS/web certificate is not a code-signing certificate. A self-signed development certificate does not establish public publisher trust or guarantee SmartScreen reputation.
- Windows SDK SignTool. The helper locates its x64 executable on `windows-2022` or PATH.
- A noninteractive private-key provider: supported HSM/cloud signing service or, **only where certificate/key policy permits export**, a password-protected PFX. Modern publicly trusted issuance commonly requires hardware-backed keys; do not assume a newly bought OV/EV certificate can be exported into a GitHub secret.
- A reachable RFC 3161 timestamp service. The default matches Microsoft’s example; the certificate provider may require a different endpoint.

| GitHub Actions setting | Kind | Purpose |
| --- | --- | --- |
| `EMERALD_WINDOWS_SIGNING=true` | Repository variable | Explicit opt-in; absent/false preserves unsigned builds |
| `WINDOWS_SIGNING_PFX_BASE64` | Secret, optional route | Base64 PKCS#12 containing one code-signing identity/private key, if export is allowed |
| `WINDOWS_SIGNING_PFX_PASSWORD` | Secret, for PFX route | PFX password; never pass it in SignTool command arguments |
| `WINDOWS_SIGNING_THUMBPRINT` | Variable, alternative route | Certificate already provisioned with its private key in CurrentUser\My; PFX import sets this automatically for that job |
| `WINDOWS_SIGNING_TIMESTAMP_URL` | Variable, optional | RFC 3161 endpoint; default `http://timestamp.digicert.com` |

PFX material is decoded only into the runner’s temporary directory, imported without `-Exportable`, and immediately removed. An `always()` step removes certificates/private keys imported by this job while leaving existing certificate-store entries intact. Prefer isolated ephemeral runners. A hardware/cloud provider requires its own setup before the packaging step; a thumbprint alone cannot supply its private key.

Managed alternatives include Microsoft Artifact Signing (formerly Trusted Signing), Azure Key Vault/HSM-backed signing, and CA-managed remote signing. These need identity validation, a compatible signing action/provider and authorization. Prefer GitHub OIDC over long-lived cloud credentials where supported. Microsoft Artifact Signing eligibility is geographic; **do not assume a Swiss provider is eligible**. No account, identity verification, subscription, permission or paid service is activated by this integration. Provider-specific authentication is not claimed to be wired by the generic certificate-store helper.

## macOS: Developer ID, notarization and stapling

Requirements: an Apple Developer Program account/team with authority to create Developer ID certificates, Xcode command-line tools, a **Developer ID Application** identity for Mach-O/app/DMG signing, a **Developer ID Installer** identity for the server’s flat PKG, and access to both private keys. Apple Development or Mac App Distribution identities are not replacements for Developer ID distribution.

| GitHub Actions setting | Kind | Purpose |
| --- | --- | --- |
| `EMERALD_MACOS_SIGNING=true` | Variable | Opt into Developer ID signing |
| `MACOS_SIGNING_IDENTITY` | Variable | Full `Developer ID Application: Publisher (TEAMID)` identity |
| `MACOS_INSTALLER_IDENTITY` | Variable | Full `Developer ID Installer: Publisher (TEAMID)` identity |
| `MACOS_SIGNING_P12_BASE64` | Secret | Base64 PKCS#12 export containing **both** identities and private keys |
| `MACOS_SIGNING_P12_PASSWORD` | Secret | Password protecting that export |
| `EMERALD_MACOS_NOTARIZE=true` | Variable | Separately opt into notarization; requires signing |
| `MACOS_NOTARY_API_KEY_BASE64` | Secret, for notarization | Base64 `.p8` App Store Connect team API private key permitted to use the notary service |
| `MACOS_NOTARY_KEY_ID` | Secret, for notarization | API key ID |
| `MACOS_NOTARY_ISSUER_ID` | Secret, for notarization | API issuer ID |

The job creates a temporary keychain, imports the two identities, configures noninteractive key access, and stores the notary API credential in that keychain. P12/P8 temporary files are removed. Cleanup restores the previous keychain search list and deletes only this job’s keychain, even after packaging failure. Secrets are passed through environment bindings; secret-bearing setup commands are not printed on failure. Keep exports within GitHub’s secret size limits and restrict secrets to reviewed release workflows/branches.

Order:

1. Sign and strictly verify the inner client/server executable, using hardened runtime and a secure timestamp. Sign/verify the completed app bundle; build the server PKG with the Installer identity and verify it with `pkgutil`.
2. If notarization is enabled, submit the app (ZIP) or PKG using `notarytool --wait`. Require JSON status `Accepted`; staple and validate the app/PKG and assess it with Gatekeeper.
3. Create the final DMG from those contents, sign and verify the image, then separately notarize, staple, validate and assess that image when enabled. This ensures both the installed payload and distributed image carry their tickets.
4. Emit the successful platform report; only after all matrix jobs succeed are final release checksums generated.

Signing without notarization is supported and is reported as such; it must not be advertised as notarized. First real Developer ID builds still require testing on both architectures and a clean Mac with quarantine/Gatekeeper. Extra hardened-runtime entitlements are not enabled speculatively: if a genuine runtime requirement is found, review and add only what that feature needs. No real Apple identity or notarization run was available for local verification.

## Validate before enabling for production

`python -m unittest discover -s packaging/tests -v` checks the unsigned fallback, signing order, missing-key and rejection paths, and truthful status reports without keys. `signing-checks.yml` additionally builds real unsigned host installers from tiny Rust payloads on every existing matrix OS; it does not publish releases or receive signing secrets. These smoke tests do not replace running the real Emerald clients/servers after signing.

For a real signed test, use a reviewed build with appropriately protected secrets. Confirm the EXE **inside** each Windows MSI, MSI signatures/timestamps and publisher trust. On macOS check both app/server payload and containers with `codesign`, `pkgutil`, `stapler` and `spctl`; launch the installed applications on a clean system. Recompute the final package SHA-256. Do not rerun signing or stapling after generating checksums. Inspect `SIGNING.json` and the release notes before describing any release as signed/notarized. Disable the opt-in variable to return to unsigned builds; do not hide an enabled signing failure with `continue-on-error`.

## Sources checked 17 December 2026

- [Microsoft: SignTool signing/verification and key storage](https://learn.microsoft.com/en-us/windows/win32/seccrypto/using-signtool-to-sign-a-file)
- [Microsoft: Artifact Signing requirements and availability](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart)
- [Apple: Notarizing macOS software](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)
- [Apple: Customizing notarization](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow)
- [Apple: Common notarization issues / correct certificate types](https://developer.apple.com/documentation/security/resolving-common-notarization-issues)
- [GitHub: Actions secrets, OIDC and Base64 binary exports](https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/use-secrets)
