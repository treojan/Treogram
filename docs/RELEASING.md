# Releasing Treogram

[The release workflow](../.github/workflows/release.yml) builds the Windows packages for version tags. The release assets retain the signed manifest format for compatibility with earlier clients. The current desktop app opens the releases page for manual updates.

## Preparing a release

1. Set the same version in [package.blood](../blood/package.blood) and the `VERSION` constant in [desktop.blood](../blood/desktop.blood). Use a semantic version such as `0.3.0` or `0.3.0-beta.1`.
2. Run `./build-installer.ps1` and the [offline UI tests](../README.md#build-on-windows). Test a new install and an upgrade in a disposable Windows account. Verify the profile, tray, alerts, Settings and uninstall.
3. Review and commit the changes. When ready to publish, push the matching version tag, for example `v0.3.0`. A tag push starts publication. Tags with a prerelease suffix create prereleases.
4. Check the published files and checksums. Use a fresh tag for any changes to a published version.

## Signing

The repository secret `TREOGRAM_SIGNING_KEY` contains the maintainer's Ed25519 PEM private key. Keep it outside the repository. [The pinned verification key](../tools/release-public-key.hex) is the matching 32-byte public key in hexadecimal. The workflow uses OpenSSL 3 to sign the exact UTF-8 bytes of the manifest, verifies the signature with the pinned public key and fails if verification fails. It removes the temporary private key after signing.

For a local release, run `./tools/sign-release.ps1` after building. Its default key path is `%USERPROFILE%\.treogram-signing\release-key.pem`. It self-tests the app, writes and verifies the signed files under `dist/release`, and prints publication instructions. Keep signing separate from development builds.

## Files

| File | Contents |
| --- | --- |
| `Treogram-Setup.exe` | Per-user Windows installer |
| `treogram-x64.exe` | Portable app |
| `update-manifest.json` | Version, executable name, SHA-256, size, minimum build and publication time |
| `update-manifest.json.sig` | Raw 64-byte Ed25519 signature over the manifest |
| `SHA256SUMS.txt` | SHA-256 hashes of the four other files |

The manifest signature authenticates the portable app through its hash. It does not sign the installer or supply an Authenticode certificate.
