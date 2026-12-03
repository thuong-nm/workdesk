# Releasing Workdesk (installers + auto-update)

Releases are built by [`.github/workflows/release.yml`](.github/workflows/release.yml) and published as GitHub
releases of **this** (public) repository, `thuong-nm/workdesk`. The same releases serve the update feed that
installed copies of Workdesk read:

```
https://github.com/thuong-nm/workdesk/releases/latest/download/latest.json
```

Installed copies check the feed shortly after start-up and periodically, download and verify a newer version in the
background, and ask before restarting into it. Settings → About → **Check for updates** checks right away.

| Platform | Installer | Updated by the app |
|---|---|---|
| Windows 10/11 x64 | `Workdesk-windows-x64-setup.exe` (NSIS) | yes (passive installer, closes and reopens Workdesk) |
| macOS (Apple Silicon + Intel) | `Workdesk-macos-universal.dmg` | yes (`.app.tar.gz`) |
| Linux x86_64 | `Workdesk-linux-x86_64.AppImage` | yes (the AppImage file is replaced) |
| Windows 10/11 x64, Microsoft Store | `Workdesk-<version>-x64.msix`, uploaded in Partner Center | no: the Store updates it ([Microsoft Store](#microsoft-store-msix)) |

Every asset of a release names its platform, with no version in the name:

| File | Purpose |
|---|---|
| `Workdesk-windows-x64-setup.exe` (+ `.sig`) | Windows installer; also the Windows update package |
| `Workdesk-macos-universal.dmg` | macOS installer |
| `Workdesk-macos-universal.app.tar.gz` (+ `.sig`) | macOS update package |
| `Workdesk-linux-x86_64.AppImage` (+ `.sig`) | Linux app; also the Linux update package |
| `latest.json` | update feed |

The workflow's publish job renames tauri-action's versioned files (`Workdesk_0.1.0_x64-setup.exe`, …) to these fixed
names and adds a **Download** table under the release notes. Permanent links therefore always download the newest
build:

```
https://github.com/thuong-nm/workdesk/releases/latest/download/Workdesk-windows-x64-setup.exe
https://github.com/thuong-nm/workdesk/releases/latest/download/Workdesk-macos-universal.dmg
https://github.com/thuong-nm/workdesk/releases/latest/download/Workdesk-linux-x86_64.AppImage
```

The MCP server is part of the app binary (`workdesk --mcp`), so it ships and updates together with the app; there is
no separate download.

Development builds (`pnpm tauri dev`) and a bare `target/release/workdesk` binary never update themselves
(Settings → About says so).

## How the workflow works

On a pushed tag `v*` (or Actions → Release → Run workflow):

1. **prepare** — reads the version from `[workspace.package]` in `Cargo.toml`; a tag must be exactly
   `v<version>`, otherwise the run fails here. Creates a **draft** release `v<version>` (or reuses the draft of an
   earlier failed run) whose text is `docs/release-notes/v<version>.md`, if that file exists.
2. **build** — three parallel jobs: Windows NSIS (`windows-latest`), macOS universal
   (`--target universal-apple-darwin --bundles app,dmg`, `macos-latest`) and Linux AppImage (`ubuntu-22.04`).
   `tauri-apps/tauri-action` builds with `--config src-tauri/tauri.updater.conf.json` (which enables the signed
   updater artifacts), signs them with the update key and uploads them to the draft.
3. **publish** — renames the assets to the fixed names, writes `latest.json` **once** (the platforms
   `darwin-aarch64`, `darwin-x86_64`, `linux-x86_64`, `windows-x86_64`, each with its signature and a URL under
   `releases/download/v<version>/`), appends the Download table and publishes the release as the latest one.

Everything uses the workflow's own `GITHUB_TOKEN` (`contents: write`); the only secrets are the update key and its
password.

## Update signing key

Every update is signed with a minisign key; the app only installs updates whose signature matches the public key
in `app/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`, with `requireSignedVersion: true`).

- Private key: `~/.tauri/workdesk-updater.key`; its password: `~/.tauri/workdesk-updater.key.password`. Both
  `chmod 600`, outside the repository (`*.key` and `*.key.password` are also in `.gitignore`). Never commit them,
  never paste them into issues, chats or logs.
- **Back both up** (password manager or offline storage). If the private key is lost, installed copies can no
  longer accept updates: every user would have to download a new installer by hand.
- **Rotation** (the key leaked, or you want a new one): generate a new pair, publish one last release signed with
  the **old** key whose `tauri.conf.json` already contains the **new** public key, then switch the GitHub secrets to
  the new key for every later release. Copies that skip that bridge release must reinstall by hand.
- Generate a pair only for the first setup or a rotation (it asks for the password; store it in the `.password`
  file):

  ```bash
  pnpm tauri signer generate -w ~/.tauri/workdesk-updater.key
  chmod 600 ~/.tauri/workdesk-updater.key ~/.tauri/workdesk-updater.key.password
  ```

  The public key (`~/.tauri/workdesk-updater.key.pub`) goes into `plugins.updater.pubkey`; it is not a secret.

## One-time setup

1. The repository must be **public** (the feed and the installers are downloaded anonymously).
2. Settings → Actions → General → Workflow permissions may stay "Read repository contents": the release workflow
   asks for `contents: write` in the jobs that need it.
3. Add the two repository secrets from the key files. These commands read the files directly, so the values never
   appear on screen or in the shell history:

   ```bash
   gh secret set TAURI_SIGNING_PRIVATE_KEY --repo thuong-nm/workdesk < ~/.tauri/workdesk-updater.key
   gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --repo thuong-nm/workdesk < ~/.tauri/workdesk-updater.key.password
   gh secret list --repo thuong-nm/workdesk
   ```

   `gh secret set` drops a trailing newline from its input, so a password file that ends with one is fine. (The
   alternative is Settings → Secrets and variables → Actions → New repository secret, pasting the file contents
   without a trailing newline.)

## Release checklist

1. Make sure `main` is green (CI) and the app works (`pnpm tauri build --debug`).
2. Bump the version. The single source is `[workspace.package]` in `Cargo.toml`; the script also refreshes
   `Cargo.lock` and keeps `package.json`, `app/package.json` and `app/ui/package.json` in step:

   ```bash
   node scripts/bump-version.mjs 0.2.0
   ```

3. Write the release notes: `docs/release-notes/v0.2.0.md` (Markdown, no top-level heading needed). They become
   the GitHub release text and the `notes` of `latest.json`, which the app shows when it offers the update. Without
   the file the release only has the Download table.
4. Commit, tag and push:

   ```bash
   git commit -am "chore: release 0.2.0"
   git tag v0.2.0
   git push origin main v0.2.0
   ```

5. Watch the **Release** workflow (`gh run watch`, roughly 15–25 minutes). It fails early if the tag does not match
   the Cargo.toml version. When it finishes, the release `v0.2.0` is published with the installers, their `.sig`
   files and `latest.json`.
6. Check the feed:

   ```bash
   curl -sL https://github.com/thuong-nm/workdesk/releases/latest/download/latest.json
   ```

   It must list `"version": "0.2.0"` and the `darwin-aarch64`, `darwin-x86_64`, `linux-x86_64` and
   `windows-x86_64` platforms. Every platform `url` must download:

   ```bash
   curl -sL https://github.com/thuong-nm/workdesk/releases/latest/download/latest.json \
     | node -e 'for (const p of Object.values(JSON.parse(require("fs").readFileSync(0)).platforms)) console.log(p.url)' \
     | xargs -n1 curl -sIL -o /dev/null -w '%{http_code} %{url_effective}\n'
   ```

   Each line must start with `200`. A 404 means the release has no `v0.2.0` tag (it shows as `untagged-…`); fix it
   with `gh api -X PATCH repos/thuong-nm/workdesk/releases/<id> -f tag_name=v0.2.0`.
7. An installed older version finds the update within a few minutes of starting (or use Settings → About → Check
   for updates).

### Re-running a failed release

If a build job fails, fix the cause if it is in the code (commit, then move the tag:
`git tag -f v0.2.0 && git push -f origin v0.2.0`, which starts a new run), or simply re-run the failed jobs
(Actions → Release → the run → Re-run failed jobs). The draft release is reused, re-uploaded files replace the old
ones, and the publish job can be re-run on its own. Once a version is **published** it cannot be released again:
bump to the next patch version instead.

## Verifying auto-update with v0.1.1

Do this once after the first release, and again after any change to the updater, the signing key or the workflow:

1. Install **v0.1.0** from the release page (Windows installer, macOS `.dmg` or Linux AppImage) and start it.
   Settings → About shows `0.1.0` and that updates are supported.
2. Release **v0.1.1** with the checklist above (`node scripts/bump-version.mjs 0.1.1`, a short
   `docs/release-notes/v0.1.1.md`, commit, tag, push) and wait for the published release and a correct
   `latest.json`.
3. In the installed v0.1.0: Settings → About → **Check for updates**. It must find 0.1.1 with its release notes,
   download and verify it, then ask to restart.
4. Accept. Windows runs the installer in passive mode (a small progress window), macOS replaces the app bundle,
   Linux replaces the AppImage file; Workdesk restarts and Settings → About shows `0.1.1`. Your board data is
   unchanged.
5. Optional negative test: point a copy at a feed whose signature does not match (see `WORKDESK_UPDATER_ENDPOINT`
   below); the update must be rejected.

**The MCP server during an update.** When Claude runs Workdesk's MCP server (`workdesk --mcp`), that process uses
the installed binary. On Windows the NSIS updater closes running Workdesk processes, including the MCP server, so
the files can be replaced; Claude reconnects to the MCP server when it is restarted (or restart Claude). On macOS
and Linux the running MCP process keeps the old binary until it is restarted.

## Microsoft Store (MSIX)

The Store gets its own Windows build: an **unsigned MSIX** package that Microsoft signs after certification and
then keeps up to date on every computer that installed it from the Store. Compared with the NSIS installer
(DECISIONS D66–D68):

- the built-in updater is off (Settings → About: "The Microsoft Store keeps this copy of Workdesk up to date");
- the data folder is the package's `%LOCALAPPDATA%\Packages\<package family>\LocalState`, not
  `%APPDATA%\io.github.thuongnm.workdesk`, so the two Windows builds can sit side by side, each with its own data;
- Claude starts the MCP server through the app execution alias
  `%LOCALAPPDATA%\Microsoft\WindowsApps\workdesk.exe` (Settings → MCP shows it), which survives updates.

Pieces: [`app/msix/AppxManifest.xml`](app/msix/AppxManifest.xml) (identity, alias, capabilities),
[`scripts/pack-msix.mjs`](scripts/pack-msix.mjs) (version, layout, logos rendered from `app-icon.svg`,
`makepri` + `makeappx`) and [`.github/workflows/msstore.yml`](.github/workflows/msstore.yml), which builds the
package for every tag `v*` next to the Release workflow (and for a push to a branch `msstore/**`, or by hand) and
keeps it as the workflow artifact `Workdesk-<version>-x64-msix`. It is not a release asset: unsigned, it only
installs through the Store.

**Version.** An MSIX version is `major.minor.patch.0`: the first part cannot be 0, the fourth is reserved for the
Store, and a pre-release has no MSIX form. `pack-msix.mjs` refuses such versions.

### One-time setup (Partner Center)

1. Create an **individual** developer account, starting at <https://storedeveloper.microsoft.com> (other entry
   points open the older flow). Registration is free; it asks for a government ID and a selfie, and the
   country/region cannot be changed later.
2. Apps and games → **New product** → MSIX or PWA app → reserve the name (**Workdesk**, or another one if it is
   taken).
3. The product → Product management → **Product identity**: copy `Package/Identity/Name`,
   `Package/Identity/Publisher` (`CN=…`) and `Package/Properties/PublisherDisplayName` into
   `app/msix/AppxManifest.xml` (`Identity Name`, `Identity Publisher`, `PublisherDisplayName`); the
   `DisplayName` elements must be the reserved name. These values are public, not secrets. Until they are in, the
   manifest has a development identity: the package installs for testing only, and the workflow warns about it.
4. Commit and push; the next tag (or a manual run of the workflow) builds a package the Store accepts.

### Submitting a version

1. Release as usual ([Release checklist](#release-checklist)). Pushing the tag also starts **Microsoft Store
   package**.
2. Download its artifact:

   ```bash
   gh run list --workflow msstore.yml --limit 3
   gh run download <run id> --name Workdesk-<version>-x64-msix
   ```

3. Partner Center → the app → **Start update** (the first time: Start your submission) → Packages: upload
   `Workdesk-<version>-x64.msix`. Keep every other section as it was unless something changed, then
   **Submit for certification** (up to three business days).

The first submission also needs:

- **Pricing and availability**: Free, the markets to offer it in.
- **Properties**: category Productivity; privacy policy URL <https://workdesk.thuongnm.info.vn/privacy>.
- **Age ratings**: the questionnaire.
- **Store listings** (English): description, short description, keywords and at least one screenshot of the app
  window as a PNG of 1366×768 or larger (the website's images are wide WebP banners, so take new ones).
- **Submission options** → restricted capability `runFullTrust`: "Workdesk is a Win32 desktop application (Tauri
  and WebView2). It needs full trust to keep its SQLite database, store the sync token in Windows Credential
  Manager and run its MCP server for Claude."

### Trying a package before submitting it

On a Windows computer with **Developer Mode** on (Settings → System → For developers), register the package from
its folder (an `.msix` is a zip):

```powershell
Expand-Archive Workdesk-<version>-x64.msix -DestinationPath $env:TEMP\workdesk-msix
Add-AppxPackage -Register $env:TEMP\workdesk-msix\AppxManifest.xml
```

Workdesk appears in the Start menu. Check Settings → About (the Store message), Settings → MCP (the alias path) and
`workdesk.exe --mcp` from a terminal (it runs the MCP server on the same data). The test copy keeps its data in its
own `LocalState` folder, so it never touches the installer build's board. Remove it with
`Get-AppxPackage Workdesk.Development | Remove-AppxPackage` (with the real identity, use its `Identity Name`).

To build a package on a Windows computer with the Windows SDK:

```powershell
cd app; pnpm tauri build --no-bundle; cd ..
node scripts/pack-msix.mjs --exe target/release/workdesk.exe   # → dist/msix/Workdesk-<version>-x64.msix
```

On another OS, `--layout-only` stops before `makepri`/`makeappx` and leaves the folder in `dist/msix/layout`.

## Notes

- Installers are not code-signed with an OS certificate yet: Windows SmartScreen ("More info → Run anyway") and
  macOS Gatekeeper (right-click the app → Open, or System Settings → Privacy & Security → Open anyway) warn on the
  **first** install. Updates installed by the app are not affected. To remove the warnings later, add an Apple
  Developer ID (signing and notarization secrets for `tauri-action`) and a Windows code-signing certificate.
- `WORKDESK_UPDATER_ENDPOINT=<url>` overrides the feed URL (testing, mirrors), e.g.
  `WORKDESK_UPDATER_ENDPOINT=http://localhost:8000/latest.json workdesk`. Updates must still be signed with the
  key embedded in the build.
- Local builds don't need the signing key: the updater artifacts (`.sig`, `.app.tar.gz`) are only produced with
  `--config src-tauri/tauri.updater.conf.json` (`bundle.createUpdaterArtifacts: true`), which only the release
  workflow passes. To try a signed build locally:

  ```bash
  export TAURI_SIGNING_PRIVATE_KEY="$(cat ~/.tauri/workdesk-updater.key)"
  export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$(cat ~/.tauri/workdesk-updater.key.password)"
  cd app && pnpm tauri build --config src-tauri/tauri.updater.conf.json
  ```
