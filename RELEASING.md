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

## Microsoft Store

Windows users can also get Workdesk from the Microsoft Store ("Work Desk"), as an MSIX package (DECISIONS
D84–D87). The Store signs and updates that copy, so its own updater is off. The NSIS installer above stays for
computers without the Store.

| File | Purpose |
|---|---|
| `packaging/msix/AppxManifest.xml` | The package manifest. `Name`, `Publisher` and `PublisherDisplayName` are copied exactly from Partner Center → Product management → Product identity; `@VERSION@` is filled in by the script |
| `packaging/msix/Assets/` | Package images, made from `app-icon.svg` by `node scripts/msix-assets.mjs` (run it again after changing the icon) |
| `packaging/msix/listing/app-tile-{300,150,71}.png` | The 1:1 Store logos (300×300, 150×150, 71×71), uploaded by hand in the Store listing |
| `scripts/package-msix.ps1` | Lays out the package, runs `makepri` and `makeappx` (Windows SDK) |
| `.github/workflows/msix.yml` | Builds the package on Windows for every `v*` tag, and by hand (Actions → MSIX → Run workflow); then submits it to the Store once approved (D135) |
| `scripts/store-notes.mjs` | Turns `docs/release-notes/v<version>.md` into the Store's "What's new" (plain text, at most 1,500 characters) and sets it in the submission |

The workflow's artifact `workdesk-msix-<version>` holds the unsigned `Workdesk_<version>_x64.msix` to upload, and
`Workdesk_<version>_x64.test.msix` with `workdesk-test.cer` to try first. On a Windows machine with the Windows SDK
the same is `pnpm --dir app tauri build --no-bundle`, then `./scripts/package-msix.ps1 -TestCopy` (output in
`target\msix\`). The package version is the Cargo version followed by `.0`; it must be higher than the version
already in the Store, and pre-releases can't be packaged.

To try a package before it reaches anyone (the workflow submits a release without waiting for this, see below):

1. As administrator: `Import-Certificate -FilePath workdesk-test.cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople`,
   then open `Workdesk_<version>_x64.test.msix`.
2. Settings → About says the Store updates Workdesk and shows the database under
   `%LOCALAPPDATA%\Packages\<package family name>\LocalState\`, which File Explorer opens.
3. Settings → MCP shows `%LOCALAPPDATA%\Microsoft\WindowsApps\workdesk.exe --mcp`; Claude Code or Claude Desktop
   configured with it lists the board, and a task Claude creates shows up in the window.
4. Signing in with Google survives a restart of the app.
5. Uninstall the test copy before installing from the Store: both have the same identity but different signatures.

### Submitting (automatic)

For a `v*` tag the workflow's second job, **Submit to the Microsoft Store**, runs as soon as the package is built,
with no approval (the owner's choice, D135). It signs in to Partner Center with the Microsoft Store Developer CLI
(`msstore`), puts the unsigned `.msix` in a new submission made from the last published one, sets **What's new** in
every listing language from the release notes (`node scripts/store-notes.mjs text docs/release-notes/v<version>.md
<version>` shows the text), checks that the listings came back otherwise unchanged, and sends the submission for
certification, which takes up to three business days. The run's summary says how it ended. To keep a release out of
the Store, cancel the MSIX run before its second job starts.

By hand: Actions → MSIX → Run workflow on `main`, with **ref** the tag (for example `v1.9.0`) and **Microsoft Store**
`draft` (a submission left as a draft in Partner Center, to look at) or `submit`. A later run replaces a draft left by
an earlier one. Don't edit a submission the workflow made in Partner Center and then run the workflow on it: once
Partner Center has changed a submission, the CLI can no longer send it. To submit by hand instead: Partner Center →
Work Desk → **Update** → Packages: upload the unsigned `.msix` and remove the old one → Store listings: **What's new**
(the text above) → Submit.

One-time setup (done for `thuong-nm/workdesk`; again only for a new app or new credentials):

1. A Microsoft Entra ID tenant associated with the Partner Center account (Account settings → Tenants), an app
   registered in it (single tenant) with a client secret, and that app added in Partner Center → User management →
   Microsoft Entra applications with the **Manager** role. One app serves every product of the account.
2. The environment `microsoft-store` (Settings → Environments): no reviewer, deployments from `main` and `v*` tags
   only (add the owner as required reviewer to approve each submission by hand again). Its secrets: `MSSTORE_TENANT_ID`, `MSSTORE_CLIENT_ID`, `MSSTORE_SELLER_ID` (Partner
   Center → Account settings) and `MSSTORE_CLIENT_SECRET`; its variable `MSSTORE_PRODUCT_ID`, the Store ID (Product
   identity). Set the secret without it showing: `gh secret set MSSTORE_CLIENT_SECRET --repo thuong-nm/workdesk
   --env microsoft-store`, then paste it when asked.
3. The client secret expires (at most 24 months after it was made): make a new one in Entra and set it again the
   same way before then, or the job fails at "Sign in to Partner Center".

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
