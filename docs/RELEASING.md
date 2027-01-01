# Releasing Treogram

Releases are built, signed and published by GitHub Actions
(`.github/workflows/release.yml`) when a version tag is pushed. Installed copies of
Treogram find new releases through the GitHub API and update themselves
(`src/updater.rs`).

## Cutting a release

1. **Bump the version** in the root `Cargo.toml`:

   ```toml
   [workspace.package]
   version = "0.3.0"        # or "0.3.0-beta.1" for a beta
   ```

   Build once (`cargo build -p treogram`) so `Cargo.lock` picks it up, then commit both
   files. CI builds with `--locked`, so a stale `Cargo.lock` fails the run.

2. **Tag and push** the commit:

   ```powershell
   git tag v0.3.0
   git push origin main v0.3.0
   ```

3. **Watch the Release workflow** in the repo's Actions tab. It:
   - checks that the tag (`v0.3.0`) matches `[workspace.package] version`, and fails if not;
   - runs the app tests, builds `target/dist/treogram.exe` and runs it with `--treogram-self-test`;
   - builds the installer (`Treogram-Setup.exe` embeds the exe, so it comes second);
   - writes `update-manifest.json`, signs it with the `TREOGRAM_SIGNING_KEY` secret and
     verifies the signature against the public key compiled into the app;
   - writes `SHA256SUMS.txt`;
   - uploads all assets to a draft, then publishes it with generated notes. A tag such as
     `v0.3.0-beta.1` is published as a **pre-release**. Published versions keep their files,
     so changes to a published build need a new version and tag.

4. **Edit the release notes** on GitHub if you like. The notes are shown in Treogram's
   Updates page (Markdown), so write them for users.

To retry an unpublished release (for example after adding the secret), go to
Actions → Release → Run workflow and enter its tag.

### Channels

- **stable** (default) only sees releases that are not marked pre-release *and* whose
  version has no pre-release suffix.
- **beta** sees both. Beta versions order the semver way:
  `0.3.0-beta.2 < 0.3.0-beta.10 < 0.3.0-rc.1 < 0.3.0`.

A release is only offered if it has all three update assets: `treogram-x64.exe`,
`update-manifest.json` and `update-manifest.json.sig`. Drafts are never offered.

## One-time setup: the signing key

Updates are signed with an Ed25519 key. The **public** half is compiled into the app
(`PUBLIC_KEY` in `src/updater.rs`). The **private** half must never be committed.

- It lives at `%USERPROFILE%\.treogram-signing\release-key.pem` on the maintainer's PC.
- **Keep a backup** of that file somewhere safe and offline (a password manager or an
  encrypted USB stick). If it is lost, no installed copy will accept updates any more;
  everyone would have to reinstall a build with a new public key by hand.
- If it ever leaks, anyone could sign updates. Generate a new key, ship a release with
  the new public key (signed with the *old* key, so existing installs accept it), then
  rotate the secret.

Give it to GitHub Actions:

1. Open the repo on GitHub → **Settings** → **Secrets and variables** → **Actions**.
2. **New repository secret**, name `TREOGRAM_SIGNING_KEY`.
3. Paste the *entire contents* of `release-key.pem`, including the
   `-----BEGIN PRIVATE KEY-----` and `-----END PRIVATE KEY-----` lines. Save.

The workflow writes the key to a temp file only while signing, deletes it straight
after, and stops with a clear error if the secret is missing or is not the key the app
trusts.

To check which public key a PEM file holds (it must print the same hex as `PUBLIC_KEY`):

```bash
# Git Bash (OpenSSL 3 ships with Git for Windows)
openssl pkey -in ~/.treogram-signing/release-key.pem -pubout -outform DER | tail -c 32 | xxd -p -c 64
```

Making a brand-new key (only for a key rotation):

```bash
openssl genpkey -algorithm ed25519 -out release-key.pem
```

## Manual releases (without Actions)

```powershell
powershell -NoProfile -File .\build-installer.ps1
if ($LASTEXITCODE -ne 0) { throw 'Build or scan failed. Stop here.' }
pwsh -NoProfile -File .\tools\sign-release.ps1
```

`sign-release.ps1` self-tests the build, puts the release files in `dist\release\`, signs
the manifest with the local key, verifies it against the app's public key, writes
`SHA256SUMS.txt` and prints the `gh release` commands to publish them. Note that pushing
the tag also starts the Release workflow; cancel that run if you publish by hand.

## How an update is verified

1. The app lists releases (`GET /repos/treojan/Treogram/releases`) with an ETag, so repeat
   checks are free `304`s. Automatic checks run at most every 6 hours; rate limits
   (`403`/`429`) are honoured until the reset time.
2. It downloads `update-manifest.json` and `update-manifest.json.sig`:

   ```json
   {"version":"0.3.0","exe":"treogram-x64.exe","sha256":"…","size":123,"min_windows_build":17763,"published":"…"}
   ```

   The `.sig` is the raw 64-byte Ed25519 signature of the manifest's exact bytes
   (`openssl pkeyutl -sign -rawin`). It must verify with the built-in public key. The
   manifest must describe the release's tag and an executable between 1 KB and 200 MB.
   If a signed release requires a newer Windows build, the download check tries the next
   eligible release.
3. It downloads `treogram-x64.exe` (only from this repo's release download URLs, HTTPS
   only), checks size and SHA-256 against the signed manifest, checks it is an x64 PE
   file, and runs it once with `--treogram-self-test` (no window; it must exit 0 within
   15 s and report the expected version).
4. Only then is it kept in `%LOCALAPPDATA%\Treogram\updates\staged\`. The signed manifest
   and file are verified again before installation. Automatic installation also checks
   the selected channel, the skipped version and whether automatic updates are enabled.

Nothing is ever downloaded from a branch, and nothing unsigned is ever run.

## How install and rollback work

- **Install**: Treogram saves the recovery record and writes and verifies the new executable
  in the installation folder. Windows allows renaming the running `Treogram.exe` to
  `Treogram.exe.old` so the verified copy can move into place. A failed move triggers a
  restore. Treogram restarts with `--updated` (or, with "install when I quit", the new
  version simply starts next time). The uninstall entry's `DisplayVersion` is updated.
- **Health check**: `updates\pending.json` counts launches of the new version until it
  has run for ~30 s with its window up. If two launches in a row end before that, the
  third launch rolls back automatically: the new exe becomes `Treogram.exe.bad`, the
  `.old` one is restored, and that version is added to `updates\bad-versions.json` so
  it is never offered again (newer versions still are).
- **Manual rollback**: while `Treogram.exe.old` exists, Settings → Updates offers to go
  back to the previous version. That also marks the current version as bad.

Files in `%LOCALAPPDATA%\Treogram\updates\`: `releases.json` (API cache), `state.json`
(last check, rate-limit reset), `staged\` + `staged.json`, `pending.json`,
`previous.json`, `bad-versions.json`. Deleting the folder resets the updater (it does not
undo an installed update).

Development builds (running from a Cargo `target\debug|release|dist` folder) can check
and download, but never replace themselves.

## Testing an update locally

Unit tests cover version ordering, release selection, signatures (including an
OpenSSL-made one), hashing, PE detection, rate limits and the file swap:

```powershell
cargo test -p treogram
cargo test -p treogram -- --ignored     # adds live HTTPS tests against github.com
```

Check a signed release folder exactly as the app would (signature with the built-in
key, manifest, hash, PE, self-test):

```powershell
$env:TREOGRAM_RELEASE_DIR = "$PWD\dist\release"
cargo test -p treogram verify_release_dir -- --ignored
```

End-to-end, without touching your real install:

1. Use a test Windows account, a VM or Windows Sandbox (the updater's state lives in
   `%LOCALAPPDATA%\Treogram`, shared with any installed copy on the same account).
2. Build an *older* version: set `[workspace.package] version` to something below the
   newest release (e.g. `0.2.9`), `cargo build --profile dist -p treogram`, and copy
   `target\dist\treogram.exe` to a plain folder such as `C:\TreoTest\Treogram.exe`
   (not under `target\`, which is treated as a dev build).
3. Publish a newer release, ideally a pre-release (`v0.3.0-beta.1`) so stable users are
   not affected, and set the test copy's update channel to **beta**.
4. Run `C:\TreoTest\Treogram.exe`, open Settings → Updates → Check now. Expect
   *available → downloading → ready*; then *Restart to update*. The folder should then
   hold `Treogram.exe` (new) and `Treogram.exe.old`, and the app should say it was updated.
5. Rollback: use *Roll back* in Settings, or simulate a crashing update by killing the
   new version (Task Manager) within 30 s of it starting, twice in a row; the next start
   restores the old version and `bad-versions.json` lists the new one.
6. Clean up: delete `C:\TreoTest` and `%LOCALAPPDATA%\Treogram\updates`, and delete or
   un-publish the test pre-release.
