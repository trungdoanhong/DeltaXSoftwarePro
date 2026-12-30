# Releasing Delta X Software Pro

Releases are built by GitHub Actions ([.github/workflows/release.yml](../.github/workflows/release.yml))
when a `v*` tag is pushed:

| Platform | Runner | Files |
|---|---|---|
| macOS universal (Apple Silicon and Intel) | `macos-latest`, `--target universal-apple-darwin` | `.dmg`, `.app.tar.gz` (update) |
| Windows x64 | `windows-latest` | NSIS `-setup.exe`, plus `.msi` for final releases |
| Linux x64 | `ubuntu-22.04` | `.AppImage`, `.deb`, `.rpm` |
| Linux ARM64 | `ubuntu-22.04-arm` | `.AppImage`, `.deb`, `.rpm` |

Everything goes into a **draft** release. Nothing is public until a maintainer reviews the
draft and presses *Publish release*.

Signing is optional; without a secret the build still succeeds:

| Secret group | Present | Absent |
|---|---|---|
| Update key | `.sig` files and `latest.json`: installed apps are offered the release | No update files: installed apps never hear of this release |
| Apple certificate (+ notarization) | Signed and notarized; opens without a warning | Ad-hoc signed; the first start needs *System Settings → Privacy & Security → Open Anyway* |
| Windows certificate | Signed installers | Unsigned; SmartScreen *More info → Run anyway* |

## How updates reach installed apps

- The app reads `https://github.com/trungdoanhong/DeltaXSoftwarePro/releases/latest/download/latest.json`
  (`plugins.updater.endpoints` in `src-tauri/tauri.conf.json`) and checks every download
  against the public key in `plugins.updater.pubkey`.
- Release builds check a few seconds after start; the operator can check from
  *Settings → About → Updates*. A newer version is announced; it is never installed on its own.
- **Installing restarts the app, so it is refused while any device is connected or any
  program runs** (the core enforces this, not only the button). The operator disconnects on
  purpose first.
- Only the operator can install: the updater plugin's own commands are not allowed in the
  webview, and the MCP server has no update tool.
- `releases/latest` skips drafts and pre-releases. To offer a beta to installed
  copies, clear *Set as a pre-release* and select *Set as the latest release*.
  Check the published feed points to this version. Otherwise clients can see an
  older release or receive a missing-feed error.
- The feed must be readable without signing in. A private release needs a
  separate public distribution endpoint for this updater.
- A build with an empty `pubkey` skips update checks. Verify the configuration
  for the target build before testing updates.

## Versioning

[Semantic Versioning](https://semver.org): `MAJOR.MINOR.PATCH`.

- **PATCH**: bug fixes.
- **MINOR**: new features; projects and settings from earlier versions keep loading.
- **MAJOR**: breaking changes (a project format that older versions cannot read).
- Pre-releases: `3.1.0-beta.1`, `3.1.0-rc.1`. Windows Installer versions are numbers only,
  so a pre-release builds just the NSIS `-setup.exe` on Windows (no `.msi`); the release
  workflow does this by itself.

The version lives in several files; change it with the script, never by hand:

| File | Field |
|---|---|
| `Cargo.toml` | `[workspace.package] version` (every crate inherits it; Tauri shows it and compares updates with it) |
| `Cargo.lock` | the entries of the workspace crates |
| `package.json`, `package-lock.json` | `version` |

```bash
node scripts/bump-version.mjs 3.1.0
```

```bash
node scripts/bump-version.mjs --check
```

CI runs `--check`; the release workflow runs `--check <tag version>` first and stops if the
tag and the files disagree.

## One-time setup: the update key

The key pair signs every update. Whoever holds the private key can ship code to every
installed copy, so it stays with the maintainer: never in the repository, a chat or an issue.

1. Generate it (asks for a password; an empty password is allowed but weaker):

   ```bash
   npx tauri signer generate -w ~/.tauri/deltax-pro.key
   ```

2. Put the **public** key (`~/.tauri/deltax-pro.key.pub`, one line of base64) into
   `plugins.updater.pubkey` in `src-tauri/tauri.conf.json` and commit it. It is not secret.

3. Give GitHub the private key and its password:

   ```bash
   gh secret set TAURI_SIGNING_PRIVATE_KEY -R trungdoanhong/DeltaXSoftwarePro < ~/.tauri/deltax-pro.key
   ```

   ```bash
   gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD -R trungdoanhong/DeltaXSoftwarePro
   ```

   ```bash
   gh secret list -R trungdoanhong/DeltaXSoftwarePro
   ```

4. **Back up `~/.tauri/deltax-pro.key` and its password** somewhere safe. If they are lost,
   installed copies can never be updated again; every user would have to reinstall by hand.

The release workflow refuses to run when the private key is set but `pubkey` is empty, so a
release can never be signed with a key the app does not know.

### Optional: Apple and Windows signing

| Secret | What |
|---|---|
| `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD` | Developer ID Application certificate (`.p12`, base64) and its password |
| `APPLE_SIGNING_IDENTITY` | e.g. `Developer ID Application: Name (TEAMID)` |
| `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` | Notarization: Apple ID, app-specific password, team |
| `WINDOWS_CERTIFICATE`, `WINDOWS_CERTIFICATE_PASSWORD` | Code-signing certificate (`.pfx`, base64) and its password |

## Each release

On `main`, changes to Cargo manifests, the lockfile or release setup start
[unsigned builds](../.github/workflows/warm-release.yml) alongside CI. They
cache compiled dependencies for the tag builds. A cache miss only costs time.
Tag builds still build from source, bundle and sign. To test the unsigned
builds on a branch, enable `check_release_builds` when dispatching CI.
That trial does not save a release cache or use signing credentials.

1. Confirm the owner has authorized each external action (push, tag and
   publication). Tag only a commit whose CI is green on every runner, including Linux ARM64.
   The commands below illustrate a final release. Check the draft flags for a beta.
2. Set the version and write the notes:

   ```bash
   node scripts/bump-version.mjs 3.1.0
   ```

   In `CHANGELOG.md`, move the notes from `## [Unreleased]` to `## [3.1.0] - YYYY-MM-DD`.
   The release text is copied from that section.

   Run `npm run check` from a clean tree.

3. Stage only the version and release note changes and inspect the staged diff.
   Commit locally with a reason and any applicable co-author trailer. After
   approval, push the release commit through the agreed review workflow and wait
   for green CI on the final main commit. Verify that HEAD is that commit.
   The authorized tag push starts the build.

   ```bash
   git tag -a v3.1.0 -m "Delta X Software Pro 3.1.0"
   git push origin v3.1.0
   ```

4. Watch the build, then check the draft has every file and, with the update key, a
   `latest.json` listing all platforms:

   ```bash
   gh run watch --exit-status
   ```

   ```bash
   gh release view v3.1.0 --json assets --jq '.assets[].name'
   ```

5. Try the installers from the draft, then publish it:

   ```bash
   gh release edit v3.1.0 --draft=false --prerelease=false --latest
   ```

6. On a machine with the previous version: *Settings → About → Check for updates*, install,
   and check the version shown after the restart. The download can take a minute.

## The first installed copy

Check that the installed build has both an update endpoint and a public key.
If either is missing, install a configured release from GitHub manually.
Future updates still require the operator to choose installation.
