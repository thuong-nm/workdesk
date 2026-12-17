# Lessons learned

One entry per bug fix, newest at the top. Keep each entry short and concrete, so the next person (or Claude) can
spot the same trap before falling into it.

Entry format:

```markdown
## YYYY-MM-DD — <short title> (<commit or PR>)

- **Symptom:** what was seen, and where (log line, screen, test).
- **Root cause:** why it happened.
- **Fix:** what changed (files / functions).
- **Verified by:** how the fix was checked, and what was not checked.
- **Lesson:** the rule to remember next time.
```

---

## 2026-12-17 — An arrow or a line couldn't be drawn inside a shape (fix: arrows and lines inside a shape)

- **Symptom:** reported by the user. With the Arrow or Line tool, a drag inside a shape drew a piece from the shape's
  outline to the pointer instead of the line dragged: (100, 100) → (300, 250) in a 600 × 400 rectangle was saved as
  (300, 406) → (300, 250). A mere click there left an arrow. In a frame with shapes in it, an arrow from one of them to
  an empty spot of the frame ended on the frame's outline.
- **Root cause:** `hit.ts` `bindTarget` binds an end to any shape around it, its inside included (right for joining two
  shapes), and the start was bound on press, before knowing where the line goes. A bound end is drawn on the outline,
  so it left the place pressed. Only the shape the start was bound to was excluded for the other end, not a frame
  around both.
- **Fix:** `bindTarget` passes over a shape or text that holds the connector's other end too. `Canvas.tsx` starts a
  connector free and works out both ends on every move, so the start is bound once the line leaves the shape; dragging
  an end of a saved connector and pulling an arrow from a connection point follow the same rule.
- **Verified by:** the same drags in headless Chrome before and after, reading the saved elements: lines inside a
  shape stay where they are dragged, a click leaves nothing, shapes in a frame connect to each other, and connectors
  between separate shapes are saved exactly as before. UI typecheck and lint. Unit test added in `logic.test.ts`, not
  run (rule 3). Not tried in the desktop app's webview. Connectors saved before keep their ends: drag the end to fix one.
- **Lesson:** whether an end is attached depends on both ends, so decide it while dragging, not on press; and try
  every tool inside a shape and inside a frame, not only between shapes on an empty sheet.

## 2026-12-09 — A Store submission's upload URL was printed in the public Actions log (c0858af)

- **Symptom:** in MSIX run 48248651280 (draft, `v1.9.0`), the log of "Fill in What's new" held the whole submission
  JSON, including `FileUploadUrl`, a signed URL that can write to the draft submission's package storage. The
  repository is public, so its Actions logs are too.
- **Root cause:** `msstore submission update` prints the updated submission on stdout, and the step left it there;
  only `submission get`, whose output was known, had been sent to a file.
- **Fix:** `.github/workflows/msix.yml`: the stdout of `submission update` and of `submission publish` (never run
  before) goes to files that are never printed. The run's logs were deleted (`DELETE …/actions/runs/48248651280/logs`,
  then a 404), the local copies too, and the next submission replaced that draft, so the URL leads nowhere.
- **Verified by:** the logs API answers 404 for that run; the next run's log has no `FileUploadUrl`.
- **Lesson:** in a public repository's CI, send the stdout of every command that talks to an API to a file unless
  its output is known to be safe, and grep the first real run's log for URLs and tokens before trusting the job.

## 2026-12-09 — The first Store submission run stopped at sign-in (923e116)

- **Symptom:** MSIX run 48246266529 (by hand, `v1.9.0`, draft): "Submit to the Microsoft Store" failed at "Sign in to
  Partner Center" with `crit: MSStore.CLI.Program[0] SellerId is not set.` from `msstore settings --enableTelemetry
  false`, exit code -1. Its environment also showed `VERSION: 1.9.0.0`.
- **Root cause:** two mistakes in the new job. `msstore` refuses every command but `reconfigure` until it has
  credentials, and the telemetry switch ran first. And the version read from the package's file name is the MSIX
  version, with a fourth part (`1.9.0.0`, RELEASING.md → Microsoft Store), so the next step would have looked for
  `docs/release-notes/v1.9.0.0.md`.
- **Fix:** `.github/workflows/msix.yml`: `reconfigure` first, then the telemetry switch; the build job also outputs
  `release` (the version without its fourth part), used for the release notes and the summary; the sign-in step
  checks that `docs/release-notes/v<release>.md` exists before anything is uploaded.
- **Verified by:** the next run by hand in draft mode (see the commit after this one). The fix itself can only be
  tried on GitHub's Windows runner with the Partner Center credentials.
- **Lesson:** read the tool's own source for what each command needs before chaining them in CI, and when a value
  comes from a file name, check which version it is (MSIX `x.y.z.0` vs the release `x.y.z`).

## 2026-12-09 — The Image Converter could fill the webview's memory

- **Symptom:** none seen yet; found in review of phase 3. The list took 200 images, and each converted one stays in
  memory as a Blob until it is saved, with no limit on their total: 200 large PNGs (a 100-megapixel one can be
  hundreds of MB) could take the webview down. New options also kept the old results until each was redone.
- **Root cause:** the only limits were per image (canvas size) and on the count, not on the bytes held.
- **Fix:** `imageConvert/logic.ts`: `MAX_HELD_BYTES` (1 GiB) and `canHold`. `imageConvert/View.tsx`: a run lets the
  results of earlier options go when it starts; an image whose result wouldn't fit beside the others is marked `full`
  (its result dropped), and the ones after it wait without being decoded; removing an image clears the `full` marks
  so they are tried again. The row says why, in en / vi / zh. D133 says so.
- **Verified by:** vitest (`canHold`; a View test where 400 MiB results stop at the third image, the fourth isn't
  decoded, and removing one converts the third); a real conversion in headless Chrome over the built UI (3 PNGs, then
  JPEG, then a removal) still works. Not run with a real gigabyte of images.
- **Lesson:** a tool that keeps what it makes in memory needs a limit on the total, not only on the count.

## 2026-12-09 — A quiet button showed no hover on a sunken panel

- **Symptom:** pointing at a quiet (icon or text) button on a `surface-sunken` panel changed nothing: the copy
  buttons on the Certificate tool's cards, and the same on board column headers, the sidebar and the Notes, Drawings
  and Tools lists.
- **Root cause:** `.btn-quiet:hover` always painted `surface-sunken`, the colour those panels already are.
- **Fix:** `app/ui/src/index.css`: the hover paints `--wd-quiet-hover`, which `.bg-surface-sunken` sets to `surface`
  and `.bg-surface` sets back to `surface-sunken`, so the nearest panel above the button decides; DESIGN.md → Buttons
  says so.
- **Verified by:** headless Chrome over the built UI with the real pointer on the button: on a certificate card and a
  board column the hovered button is `surface` on the `surface-sunken` panel, in paper and night (screenshots); a
  quiet button outside a sunken panel still hovers `surface-sunken`. Other themes not looked at one by one (they
  define the same two roles).
- **Lesson:** a hover or selection wash must differ from what is behind it; when a component can sit on more than
  one surface, take the wash from the surface (an inherited custom property), not a fixed role.

## 2026-12-09 — The UI stopped building on Windows: `Read.tsx` beside `read.ts` (broken since 2202230)

- **Symptom:** CI's "Rust on Windows (clippy)" job failed at `pnpm ui:build` from 2202230 on: `TS1149: File name
  '…/qrCode/Read.ts' differs from already included file name '…/qrCode/read.ts' only in casing` and `Module './Read'
  has no exported member 'ReadPane'`. Typecheck, build and tests passed on Linux, and the Linux CI jobs were green.
- **Root cause:** the QR Code tool had its reading logic in `read.ts` and its reading pane in `Read.tsx`. On a
  case-insensitive file system (Windows, and macOS by default) `import './Read'` tries `Read.ts` first, which is
  `read.ts`, so the view got the logic file. The release's Windows and macOS builds would have failed the same way.
- **Fix:** the panes are named after what they export, `qrCode/MakePane.tsx` and `qrCode/ReadPane.tsx`. A new
  `app/ui/scripts/check-names.mjs`, run by `pnpm lint`, fails when two names in one folder of `src/` differ only in
  case once the extension is dropped (folders included).
- **Verified by:** typecheck, lint and the QR tests on Linux; the check fails on a copy of the old folder and passes on
  `src/`; CI's Windows job after the push. Not checked on macOS (no macOS job in CI).
- **Lesson:** this machine's file system tells `read.ts` and `Read.tsx` apart and the users' don't. Don't give two
  files in a folder names that differ only in case; `pnpm lint` now catches it before CI's Windows job does.

## 2026-12-09 — Reading a QR code would have crashed in the built app only (Tools phase 3, before its commit)

- **Symptom:** in the production build the QR Code tool's reader threw "jsQR is not a function"; vitest and
  `vite dev` read codes fine.
- **Root cause:** `jsqr` is CommonJS marked `__esModule` (`exports.default = jsQR`). Vite's dev server and vitest hand
  its default import over as the function, but the production bundler, in this `"type": "module"` package, hands over
  `module.exports` itself, `{ default: jsQR }`.
- **Fix:** `qrCode/read.ts` takes `.default` when it is there, else the import itself.
- **Verified by:** the built worker bundles run in Node (the QR worker reads its test code), and the QR tool reads a
  code under the app's CSP in headless Chrome and in WebKitGTK 2.52 from a `vite build`. `cronstrue`, the other
  CommonJS default import, works because it also exports `toString` at the top.
- **Lesson:** a default import from a CommonJS package can differ between dev / tests and the build. For any new
  CommonJS dependency, run the tool from a real `vite build`, not only from vitest.

## 2026-12-09 — A test's string broke the production build's CSS (Tools phase 2, before its commit)

- **Symptom:** `vite build` (minified) failed in lightningcss with "Unexpected token Semicolon"; `vite dev` and the
  typecheck were fine.
- **Root cause:** Tailwind's `content` globs took every `src/**/*.{ts,tsx}`, tests included. A JSONPath test has the
  query `'$[-100:100]'`, which Tailwind read as an arbitrary-property class and turned into the invalid rule
  `.\[-100\:100\]{-100:100}`; the minifier refuses it.
- **Fix:** `tailwind.config.ts` leaves out `!./src/**/*.test.{ts,tsx}`: tests are not the UI.
- **Verified by:** the production build into a scratch folder succeeds, and its CSS has no such rule.
- **Lesson:** anything in a scanned file that looks like `[a:b]` becomes CSS. Keep the globs to what ships, and run a
  real `vite build` before committing UI work, since dev mode doesn't minify.

## 2026-12-09 — Saving a big result from a tool ran out of memory (fix: tools base64 and files_save)

- **Symptom:** found reviewing the GZIP tool: in Node, `bytesToBase64` took 4.3 s and about 3.2 GB for 64 MB, and
  threw "Invalid array length" from about 100 MB, so saving a large `.gz` would fail. Every tool's Save went through
  it.
- **Root cause:** `bytesToBase64` pushed one string per character into an array before joining it (four strings per
  three bytes), and `files_save` took the file as base64 text inside the JSON arguments, so the bytes were copied as a
  string at least twice more on the way.
- **Fix:** `tools/lib/bytes.ts` encodes with `btoa` 24 KB at a time (JavaScriptCore refuses more than 65 536
  arguments to `String.fromCharCode`) and decodes into a typed array. `files_save` now takes the bytes raw as the
  request's body (`InvokeBody::Raw`) and the path in an `x-workdesk-path` header, so no base64 is made at all.
- **Verified by:** `bytes.test.ts` (chunk edges, URL-safe, round trip of 100 000 bytes) and the Rust unit tests of
  `files_save` (bytes, empty file, folder, percent-encoded path). Not verified: a real save dialog and a save of
  hundreds of MB in the Tauri webviews.
- **Lesson:** byte paths must scale to the size the tool accepts; test them at that size, not with "abc". Over Tauri
  IPC, send bytes as a raw body, not inside JSON.

## 2026-12-08 — Icons and pictures given a smaller or larger size kept their default one (fix: cn)

- **Symptom:** found while adding the AI app marks: an `<Icon className="size-4">` was 20 px, not 16 (measured in
  headless Chrome). The same held for every icon given `size-3`/`size-4` (cards, task panel, Report, notifications,
  …), for the 16 px author pictures in the task panel (24 px) and for the 48 px picture in Settings → Account (24 px).
- **Root cause:** `Icon`, `Avatar` and the other marks put their default size first and the caller's after it
  (`cn('size-5', className)`), expecting the later class to win. `cn` only joined the classes, and with two `size-*`
  classes CSS applies the one Tailwind writes last, which it orders by name (`size-12`, `size-3`, `size-4`, `size-5`,
  `size-6`, `size-8`, `size-avatar`): only a caller's `size-6`/`size-8` ever won over `size-5`.
- **Fix:** `lib/cn.ts` keeps only the last `size-*` class of each variant prefix (`wide:size-6` is its own), so a
  caller's size always replaces the component's default.
- **Verified by:** a script that visits Board, the task panel, notifications, Report, Notes, Drawings, Trash and
  Settings → Account (mock backend, paper and night) and compares every element's width with its last `size-*` class:
  0 mismatches with the fix, 19–43 per screen with the old `cn`; screenshots looked at. UI typecheck and lint. New
  unit tests in `cn.test.ts`, not run (rule 3).
- **Lesson:** two Tailwind classes for the same property don't resolve by their order in `class`; a component that
  lets callers override a default must drop its own class (here `cn` does it for sizes) — and check an override by
  measuring the rendered element, not by reading the class list.

## 2026-12-07 — A freehand stroke changed shape when the button was released (fix/drawings)

- **Symptom:** reported by the user as "the drawing isn't accurate". A W drawn with the pen looked right while drawing,
  then on release lost both bottoms of its V's and got thinner (headless Chrome, the input path overlaid in red):
  165 drawn points were stored as 5.
- **Root cause:** `Canvas.tsx` simplified the points on release (Ramer–Douglas–Peucker, 0.6 px), which keeps only the
  corners of straight runs. perfect-freehand's streamline and simulated pressure depend on how close together the
  points are: with a few far-apart points it cuts the corners and thins the line, so the saved stroke was not the one
  drawn.
- **Fix:** the points are kept as they will be stored while drawing (one decimal, at least a screen pixel apart) and
  stored as they are (`geometry.ts` `strokeToStore`); only a stroke over 5 000 points or 100 KiB is simplified.
  Strokes saved before keep their few points and still look as they did.
- **Verified by:** the same run: 165 points stored, the saved W on the red path at 100 % and 150 % scaling; UI
  typecheck and lint. New unit tests in `logic.test.ts`, not run (rule 3). Not tried with a real stylus or in the
  desktop app's webview.
- **Lesson:** a stroke renderer that smooths over its input (streamline, simulated pressure) must be given the same
  points when it redraws a saved stroke as it had while drawing; thin the points before drawing, never after.

## 2026-12-07 — Typing in an empty shape made a loose text; a selected empty shape couldn't be dragged by its inside (fix/drawings)

- **Symptom:** a double-click inside an unfilled rectangle or diamond (or a click there with the Text tool) started a
  free text at the pointer, left-aligned and not attached to the shape, instead of its label; pressing inside a
  selected unfilled shape to drag it cleared the selection and drew a selection box.
- **Root cause:** both went through `topHit`, which picks an unfilled shape by its outline only (right for a first
  click, D103's Excalidraw behaviour), with nothing after it for "inside a shape" or "inside the selection".
- **Fix:** `hit.ts` `textTarget`: the text or shape under the pointer, else the topmost shape whose outline encloses
  it; the double-click and the Text tool use it. `Canvas.tsx`: a press inside the selection's frame on none of its
  elements starts a move; a click there without a drag clears the selection, as before.
- **Verified by:** headless Chrome runs: the label is the shape's text, centred; a free text still appears on empty
  sheet; the rectangle moves by the drag; arrows, resize, undo/redo, eraser and highlighter unchanged. UI typecheck
  and lint. Unit tests added for `textTarget`, not run (rule 3).
- **Lesson:** when a hit test is made strict for one gesture (selecting by the outline), check every other gesture
  that reuses it (typing, dragging) against the editor it copies.

## 2026-12-06 — Indigo's selected tool looked like a hovered one; Blueprint's menus had no depth (feat/style-themes)

- **Symptom:** found by a review before 1.7.0. In Indigo the selected drawing tool, the current module in the
  sidebar and the selected zoom / style buttons were a pale lavender (`accent` `#e6e4fd`) barely different from the
  `surface-sunken` that hover paints (ΔE 11; Blueprint 16, Nocturne 22, paper 48). In Blueprint a context menu over a
  white card was told apart only by a 1px grey line. The textareas' frame (`line`) was 1.3–1.7:1 on white in the
  clean themes.
- **Root cause:** `check-contrast.mjs` only checked *text* on `accent`, never `accent` against the backgrounds it
  marks; `.sketchy` frames both what lies on the page and what floats over it, so a flat theme (`--wd-shadow: none`)
  flattened menus and panels too; a textarea's only edge used the decorative `line` role.
- **Fix:** stronger accents (Indigo `#c2bcf8`, Blueprint `#a6c8ff`, Nocturne `#5e4d8f`); a new colour role
  `field-line` for textarea frames (= ink in paper); `shadow-float` / `--wd-shadow-float` on menus, popovers, the task
  panel, dialogs, toasts and the drawing toolbars (= `--wd-shadow` except in Blueprint). `check-contrast.mjs` now
  wants `accent` ΔE ≥ 30 from `canvas`, `surface`, `surface-sunken` and `field-line` ≥ 3:1. Blueprint's turned-off
  shadows are `0 0 #0000` instead of `none`, because Tailwind writes `ring, ring, var(--tw-shadow)` and `…, none` is
  an invalid value that would also drop a ring.
- **Verified by:** `pnpm lint` (the old Indigo accent fails the new rule), 331 UI tests, headless screenshots of the
  four themes (menu, panel, Updates composer, open drawing); paper and night are pixel-identical to main. Not checked
  in the real Tauri webviews.
- **Lesson:** when a colour is the *only* sign of a state, check it against its background, not just the text on it;
  and keep "on the page" and "over the page" depth apart, so a flat theme can stay flat without flattening overlays.

## 2026-12-06 — Switches, the editor's textarea and the drawing swatches had no border (feat/style-themes)

- **Symptom:** found while making themes. Settings → Board → Fields: a switch that is off showed only its round
  knob, no track; the description / note textarea had no sketch frame (only the dashed focus outline); the
  Drawings colour swatches had none either (a pale swatch vanished on the panel).
- **Root cause:** they used `border-2`. `tailwind.config.ts` replaces `borderWidth` with `0`, `DEFAULT` (2px) and
  `thin`, so Tailwind generated no `.border-2` class and dropped it without a warning; preflight's `border-width: 0`
  won. The code read right, so nobody noticed since the first UI commit.
- **Fix:** `border-2` → `border` in `MarkdownEditor.tsx` (both variants, so the page textarea still lines up with the
  rendered text), `Switch.tsx` and `PropertiesPanel.tsx`; `check-design.mjs` now rejects `border-<n>` /
  `border-x-<n>` … (`border-width` rule).
- **Verified by:** headless screenshots of Settings → Board and an open description editor in paper and night (the
  track and the frame are back); the new lint rule flags all five old uses and passes after the fix.
- **Lesson:** with a replaced Tailwind theme, a utility outside the theme is silently dropped — keep the design lint's
  list of allowed sizes in step with every replaced key.

## 2026-12-04 — What an AI app did through MCP was signed "Claude" again (merge of main into feat/task-details)

- **Symptom:** found while merging. `feat/task-details` credits MCP writes through the store's author, set to
  `"Claude"` when the MCP server opens the database; main (D111) signs updates with the connecting app's name. Merged
  as is, the store's author wins in `board::add_task_update`, so Cursor's updates would read "Claude" and main's stdio
  test `updates_are_signed_with_the_app_name` would fail. No textual conflict pointed at it.
- **Root cause:** two branches each decided who signs MCP writes, in different places (`Store::set_author` in
  `crates/mcp/src/lib.rs` vs `client::author(&peer)` per tool).
- **Fix:** the MCP server overrides `ServerHandler::initialize` to keep `client::author_for(clientInfo)` in `Db`,
  and `Db::with` sets it as the store's author before each call, so a task's creator, an update's author and a column
  change all carry the app's name (D122 amended).
- **Verified by:** `cargo test -p workdesk-mcp` (stdio tests: `created_by` is the handshake's app, `"Cursor"` /
  `"Acme Agent"` / `"AI"` for tasks and updates; the Claude Code handshake still signs "Claude").
- **Lesson:** after a merge, grep for the other branch's rules (here: who an MCP write is credited to), not only the
  files git flagged.

## 2026-12-04 — Two branches both added core migration 0008 (merge of main into feat/task-details)

- **Symptom:** found while merging; no conflict in the file list because the names differ
  (`0008_drawings.sql` released in 1.4.0, `0008_task_codes_authors_avatars.sql` on the branch). Only `store.rs`'s list
  conflicted. Shipping the branch's file as 0008 would have left a 1.4 database (already at version 9) without its
  columns. The server migration `20261204000001_numbers_avatars` also sorted before two migrations production had
  already run. `tests/migrations.rs` had not pinned 0008 and 0009 after the 1.4.0 release either.
- **Root cause:** migration numbers are chosen per branch; the first branch to release takes the number.
- **Fix:** the branch's migration is `0010_task_codes_authors_avatars.sql` (after 0008 and 0009), its upgrade test
  starts from a schema-v9 (1.4) database, the released 0008 and 0009 are pinned, and the server migration is
  `20261204300000_numbers_avatars.sql`.
- **Verified by:** `cargo test -p workdesk-core` (`released_migrations_are_unchanged`,
  `a_database_from_before_task_codes_upgrades_and_numbers_its_tasks`, `migrations_are_valid`); the server's migration
  was compiled, not run against PostgreSQL.
- **Lesson:** when a branch merges after a release, renumber its migrations past the released ones and pin what was
  released, before anything else.

## 2026-12-04 — An unchanged element made its drawing look edited (fix after 79a84b8)

- **Symptom:** found in review. Sending an element again with the same properties (a drag that ends where it
  started) wrote no element row, but moved the drawing's `updated_at`: it jumped up the "recently changed" list and
  a sync write was queued.
- **Root cause:** `drawings::elements::write_changes` bumped the drawing whenever `upserts` was non-empty, although
  the upsert's `ON CONFLICT … DO UPDATE … WHERE <something differs>` correctly wrote nothing.
- **Fix:** `write_changes` adds up the rows each upsert and erasure changed (`execute` returns 0 for a filtered
  conflict) and moves `updated_at` only when that is above 0.
- **Verified by:** `drawings::tests::apply_writes_whole_elements_and_reads_them_back_in_stacking_order` now checks
  the drawing's `hlc`, `version` and `updated_at`; it fails with the old condition and passes with the new one.
- **Lesson:** when a write can be a no-op, decide follow-up writes from the rows actually changed, not from what was
  asked.

## 2026-12-04 — Any MCP client with "cursor" in its name signed as Cursor (fix after a5d1539)

- **Symptom:** found in review. A client named `precursor-agent` (or anything containing "windsurf") would sign its
  task updates "Cursor" (or "Windsurf") instead of its own name.
- **Root cause:** `crates/mcp/src/client.rs` matched those two with `Match::Contains`; only "zed" was guarded.
- **Fix:** both are `Match::Prefix` (Cursor sends `cursor-vscode`); `Match::Contains` is gone.
- **Verified by:** the unit test `other_apps_sign_with_their_title_else_their_name` and the stdio test of authors.
- **Lesson:** match a client id on its start or exactly; a substring match lets unrelated names in.

## 2026-12-04 — Background preferences: a failed save still changed behaviour; start-up waited on the profile lock (fix after eb56eab)

- **Symptom:** found in review. `background_set` changed the in-memory switch before saving it, so a failed save left
  Workdesk acting on a value the UI had put back. `load_preferences` ran `block_on(profiles.device_setting(…))`,
  which takes the profile lock, during `setup`, so a stopping sync or a sign-in could hold up the first window.
- **Root cause:** state was updated optimistically, and start-up reused the async, locked accessor made for commands.
- **Fix:** `background::set_preference` saves first and sets the flag only on success;
  `Profiles::device_settings_now` / `set_device_setting_now` read and write the local database on their own
  connection, without the lock.
- **Verified by:** clippy, the app crate's tests, a start on a scratch `WORKDESK_DB`. A failing save was not
  reproduced.
- **Lesson:** change in-memory state only after the write that backs it succeeded; nothing on the start-up path may
  wait on a lock that background work holds.

## 2026-12-04 — Started with the computer, Workdesk could be unreachable or stay hidden after an update (fix after eb56eab)

- **Symptom:** found in review. With `--background` and no tray (Linux without AppIndicator), the window was never
  shown and nothing could bring it back. After an update installed from a copy started with the computer, the
  restarted app stayed hidden in the tray, as if the update had closed it.
- **Root cause:** `show_at_start` only checked the argument, not whether a tray exists. A restart passes the old
  arguments on: `app.restart()` on Linux/macOS, and on Windows the updater hands them to the NSIS installer
  (`/ARGS`), which relaunches the app. A first fix with an environment variable set after `install` could never work
  on Windows, where `install` exits the process.
- **Fix:** `background::show_at_start` shows and minimises the window when there is no tray. Before installing,
  `updater::install_and_restart` sets `background.showAtNextStart` in the local database (cleared again if the
  install fails); `load_preferences` reads it, shows the window once and clears it.
- **Verified by:** clippy; on a scratch `WORKDESK_DB`, a `--background` start with the marker set cleared it. The
  window, the tray and a real update restart were not seen (WSL), and not tried on Windows or macOS.
- **Lesson:** a flag meant for one start must survive however the next process is launched; on Windows an update
  goes through the installer, so only state on disk reaches the new copy.

## 2026-12-04 — A long notification history was announced as news (fix after 39c1cfe)

- **Symptom:** found in review. On a new device, only the first page of the server's notification feed was treated
  as history; events on later pages, or fetched in the next cycle (5 pages per cycle), became system notifications
  and in-app toasts all at once.
- **Root cause:** "history" meant "fetched while there was no cursor yet", which is true only for the first page.
  The UI likewise toasted everything it had not listed before.
- **Fix:** `notifications::store_page` records the first fetch's time (`sync_state.notifications_since`); events
  created up to then are history (announced; read when more than a day older). The UI store toasts only events
  created after its first list (minus 5 minutes of clock margin).
- **Verified by:** `sync_notifications::a_long_history_is_never_announced_even_over_several_cycles` (13 events, page
  size 2), the core unit tests, and the UI test "no toast for what was recorded before the first list".
- **Lesson:** "first" must be defined by something that stays true across pages and cycles (a time), not by the
  state of a cursor that the first page already moves.

## 2026-12-04 — The admin page showed its sign-in form above the dashboard (fixed before the first commit)

- **Symptom:** in headless Chrome, after signing in on `/admin`, the "Đăng nhập" card stayed on top of the dashboard.
- **Root cause:** `site/assets/admin.css` gave `.admin-login` `display: flex`; an author rule beats the user-agent
  `[hidden] { display: none }`, so setting `hidden` from `admin.js` hid nothing.
- **Fix:** `.admin [hidden] { display: none !important; }` at the top of `admin.css`.
- **Verified by:** the same headless Chrome run (login, dashboard, logout) at 1280 and 390 px wide, screenshots
  checked.
- **Lesson:** any element toggled with `hidden` that also gets a `display` rule needs a `[hidden]` override; look at a
  screenshot after each state change, not only at the DOM.

## 2026-12-04 — A new free text vanished as soon as it was created (Drawings module, before c718f1f)

- **Symptom:** in the browser preview, clicking with the Text tool opened no lasting text box: the typed words were
  never drawn and no element was written (headless Chrome screenshots of the drawing sheet).
- **Root cause:** two things ended the typing at once. Choosing the tool back (Select) after drawing cleared the
  element being edited, and it ran after the editor had opened. And the text was started on `pointerdown`: the
  browser's default action of that press then moved the focus to the sheet (a focusable `div`), so the textarea's
  blur ended an empty edit, which drops a new text.
- **Fix:** `editor/Canvas.tsx`: the Text tool starts the text on `pointerup` (gesture `text`), and `startText`
  changes the tool before it opens the editor.
- **Verified by:** the screenshot run again shows the text, written and selected; UI typecheck, lint and the vitest
  suite pass. Not tried in the desktop app's webview.
- **Lesson:** don't open something that needs the focus from a `pointerdown` / `mousedown` handler: the press's
  default focus change runs after the handler. Open it on release, or prevent the default.

## 2026-12-04 — New colour tokens were missing in a running dev server (Drawings module, before c718f1f)

- **Symptom:** the properties panel showed 2 of the 6 stroke swatches; `bg-pen-*` classes had no CSS in the Vite
  dev server, though `pnpm ui:build` produced them.
- **Root cause:** `tailwind.config.ts` `require`s `tokens.generated.cjs`. A dev server started before the tokens were
  regenerated keeps the old module in Node's require cache; touching the config does not reload it.
- **Fix:** nothing in the code. A dev server must be restarted after `pnpm tokens`; the screenshots of this change
  added the four rules by hand because the running server belonged to another session.
- **Verified by:** `grep bg-pen- app/ui/dist/assets/*.css` after the build lists all four.
- **Lesson:** after regenerating design tokens, restart `pnpm dev` (or check against a production build) before
  judging colours on screen.

## 2026-12-03 — The Store manifest's protocol used an attribute makeappx refuses (fix after a4b0c1e)

- **Symptom:** MSIX run 47147790221 (started by hand on the branch, before any release) failed in makeappx: "The
  attribute 'Parameters' on the element '{…/uap/windows10}Protocol' is not defined in the DTD/Schema".
- **Root cause:** a packaged desktop app passes the link on its command line with `Parameters`, which exists on
  `uap3:Protocol`, not on `uap:Protocol`.
- **Fix:** `packaging/msix/AppxManifest.xml` declares `<uap3:Extension Category="windows.protocol">` with
  `<uap3:Protocol Name="workdesk" Parameters="&quot;%1&quot;" />`.
- **Verified by:** MSIX run 47152276904 packed the package. Installing it and opening a `workdesk://` link on Windows
  was not tried.
- **Lesson:** a manifest change can only be checked by makeappx: run the MSIX workflow on the branch before tagging.

## 2026-12-03 — Protocol 4 made the header "+4" acceptable (36f635c)

- **Symptom:** CI run 47144263461 failed `protocol::tests::supported_range` (`crates/server/src/protocol.rs`):
  `"+4"`, listed as an invalid `Workdesk-Protocol` value, negotiated as version 4. Server tests are only compiled
  locally, so CI was the first to run it.
- **Root cause:** `u32::from_str` accepts a leading `+`. While 3 was the newest version, `+4` parsed to 4 and was out
  of range anyway; once the server spoke 4, the same parse made it valid.
- **Fix:** `negotiate` takes ASCII digits only before parsing.
- **Verified by:** the next CI run of the branch (server unit and API tests with PostgreSQL); clippy and fmt clean.
- **Lesson:** when a range check hides a lenient parse, raising the range exposes it: validate the text itself.

## 2026-12-03 — An e2e test expected a stamp on a sort key that did not change (fix commit after 04533ef)

- **Symptom:** CI run 47072929070 failed `sharing::a_project_created_offline_is_registered_shared_by_email_and_edited_by_both`
  (`crates/e2e/tests/e2e/sharing.rs`): "sort_key is Bo's change", but the stamp was still Ada's from the task's
  creation. It was the first time this test ran (e2e tests are compiled, not run, locally).
- **Root cause:** the test, not the sync code. The task was alone in its column and Bo moved it to the top of an
  empty column, so `sortkey::between(None, None)` gave the same key again. The triggers stamp only the columns an
  update really changes (D69), so the sort key rightly kept its creation stamp.
- **Fix:** the test asserts that the move kept the sort key and that its stamp is still the creation stamp, and
  expects Bo's stamp only on `description`, `column_id` and `updated_at`.
- **Verified by:** the e2e crate compiles (`cargo test -p workdesk-e2e --no-run`), fmt and clippy are clean. The
  test itself runs only on CI.
- **Lesson:** a test about per-field stamps must expect a new stamp only on values that really change. A move into
  an empty column keeps the key of a task that was alone.

## 2026-12-03 — A sync regression test failed on CI one run in ten (fix commit after bab2d8d)

- **Symptom:** CI run 47071697311 failed `an_orphan_update_stays_parked_without_any_effect`
  (`crates/core/tests/sync_regressions.rs`): the task was still there after a purge that should have won. It passed
  when run alone (30 of 30) and failed about once in ten runs of the whole file.
- **Root cause:** the HLC clock is one `static` per process, as the app needs. The tests in a binary run in
  parallel, and some apply versions stamped up to a minute in the future, which moves the shared clock ahead. The
  helper `hlc_at(offset)` used the wall clock, so "now + 5 s" could be older than a task this test had just
  created with the advanced clock, and the purge lost.
- **Fix:** `hlc_at` counts from the later of the wall clock and `sync::hlc::clock().last()`.
- **Verified by:** the whole file 40 times in a row with no failure (before: 1 failure in 10); the core tests.
- **Lesson:** in tests that share a process-wide clock, derive "later than X" from that clock, never from the wall
  time alone.

## 2026-12-03 — "Sort by" ran into "New task" on a narrow window (UI work after 0.1.1)

- **Symptom:** at a window about 820px wide, the board header's "Sort by" control overlapped the "New task"
  button. A UI agent saw it while taking screenshots; it was there before the notification work.
- **Root cause:** the search-and-filters group in `BoardHeader.tsx` is `flex-1 min-w-0`, so it could shrink below
  its content, while its children (fixed-width selects, the sort control) neither shrink nor wrap: the content
  overflowed onto the button.
- **Fix:** the group wraps (`flex-wrap gap-x-4 gap-y-3`): search and filters stay on one line when they fit and
  move to a second line inside the header when they do not.
- **Verified by:** screenshots of the mock UI at 820px (two lines, no overlap) and 1440px (one line, unchanged);
  `pnpm ui:check`. Not checked in the Tauri window.
- **Lesson:** a `min-w-0` flex child whose own children cannot shrink must be allowed to wrap, or it overflows
  silently.

## 2026-12-03 — A sync engine ran with another account's session (protocol 3 work, before its first commit)

- **Symptom:** an e2e test, read rather than run, showed that a database of account X synced with Y's session
  returned `Ok`. Its pull read Y's stream, the records were dropped, and X's pull cursor jumped past changes from X's
  other computer, which it then never received.
- **Root cause:** `check_account` (`crates/core/src/sync/engine.rs`) compared the database only with the workspace
  id given to `SyncEngine::new`, never with the session's user (`transport.user()`). Under protocol 2 the server's
  `400` on the push hid this, but only when something was waiting to be pushed.
- **Fix:** the engine compares the session's user and workspace with the database before the first request and
  again before every write (`check_session`), and stops with `wrong_account` without moving any cursor.
- **Verified by:** core tests `an_engine_given_another_accounts_session_refuses_to_run` and
  `a_session_that_learns_it_is_another_account_is_refused_before_anything_is_written`. The e2e test of the same
  name was compiled, not run.
- **Lesson:** check who a session belongs to before trusting the server to refuse. A pull with the wrong token
  succeeds and corrupts the cursor.

## 2026-12-03 — A deleted project that had never been registered came back (protocol 3 work, before its first commit)

- **Symptom:** the review found that a project deleted locally while it was still unregistered came back as an
  empty placeholder after the next refresh. This happened when the registration POST had reached the server but its
  answer was lost, or when a sync was registering the project at that moment.
- **Root cause:** deleting an unregistered project left no trace, and `mark_registered` upserted the `projects`
  row.
- **Fix:** the deletion is recorded in `sync_state.deleted_projects` in the same transaction.
  `apply_project_list` and `mark_registered` skip those ids, and the engine sends `DELETE /v1/projects/{id}` until
  the server answers OK or 404.
- **Verified by:** core tests in `crates/core/tests/sync_regressions.rs`, including
  `a_project_deleted_while_it_is_being_registered_stays_deleted`.
- **Lesson:** a local delete of something the server may already hold needs a tombstone, and every later write must
  respect it.

## 2026-12-03 — References to another workspace were accepted on apply (protocol 3 work, before its first commit)

- **Symptom:** the review found that a pulled project task could point at a column, type or person of the personal
  board, or of another project.
- **Root cause:** the apply step checked only that the referenced row existed, not that it belonged to the
  record's own workspace.
- **Fix:** a column, type, task or field of another workspace counts as missing, so the record waits in the inbox,
  and assignees are filtered with `is_person_of(person, workspace)`.
- **Verified by:** core test `references_to_another_workspace_count_as_missing`.
- **Lesson:** once one database holds several workspaces, every reference check includes the workspace.

## 2026-12-03 — Client and server broke equal-stamp ties differently (protocol 3 work, before its first commit)

- **Symptom:** the review found that a task whose assignees named an unknown person was pushed again on every cycle
  and never became clean. Against the in-memory fake server, which used the client's rule, it erased the assignee
  instead.
- **Root cause:** on equal field stamps the client kept the greater value, while the server kept the stored one.
  The client also wrote assignee lists lossily: it skipped unknown ids but kept the remote stamp.
- **Fix:** `merge_records(mine, theirs)` lets `theirs` (the server) stand on a tie. The client compares against the
  remote as it can store it (unknown people filtered). The fake server merges with the same function. The spec
  states the tie rule.
- **Verified by:** core unit test `on_equal_stamps_theirs_stands` and `an_unknown_assignee_does_not_make_a_push_loop`,
  which runs against the server's own `merge.rs`.
- **Lesson:** a merge rule shared by client and server must agree in every branch, ties included. Test fakes must
  use the real rule, or they hide the difference.

## 2026-12-03 — A merged row was marked clean while the server lacked its data (protocol 3 work, before its first commit)

- **Symptom:** the review found that two devices could disagree for good. One case was a purge between versions:
  the client kept "C title" while the server stored an older title. Another was a due date set on a task whose
  server record had no `due_date` key: the client marked it clean and never pushed it.
- **Root cause:** after a merge, `dirty && !covers(result, remote)` could only clear the dirty flag, never set it,
  and `covers` looked only at keys the remote had.
- **Fix:** `differs()` in `crates/core/src/sync/merge.rs`. A row is dirty exactly when the merge result differs
  from the remote in any value, field stamp, `deleted` or the record stamp, reading the remote's missing keys as the
  column default at the remote's record stamp.
- **Verified by:** core tests `a_clean_row_whose_merge_differs_from_the_server_is_pushed` and
  `a_change_to_a_key_the_server_version_lacks_is_pushed`.
- **Lesson:** decide "push again?" by comparing the whole result with what the server holds, not by asking whether
  the remote covers the local change.
