# Release signing: secrets-gated steps, tag builds must be signed

- Date: 2026-11-05
- Status: superseded by `2026-12-18-unsigned-preview-releases.md`

## Decision

`.github/workflows/release.yml` signs only when secrets exist. Windows: Azure Trusted Signing (`azure/trusted-signing-action`) when `AZURE_TENANT_ID` is set, otherwise signtool with a PFX in `WINDOWS_CERT_PFX`. It signs `prepstick.exe` and every llama.cpp `.exe`/`.dll`, never the Microsoft VC++ DLLs. macOS: Developer ID with hardened runtime and timestamps (`make-app.sh --sign`), notarization with `notarytool` using an App Store Connect API key, then `stapler staple` and `spctl` assessment, then `SHA256SUMS` is rewritten. A `v*` tag push fails if either platform's secrets are missing; a manual run may build unsigned test images.

## Why

Signing cannot run until the Apple Developer ID and Windows signing accounts exist (plan, Phase 0), but the steps should be real so the first signed build needs only secrets. An API key avoids Apple ID two-factor prompts and app-specific passwords in CI. Failing unsigned tag builds keeps an unsigned image from being shipped by accident.
