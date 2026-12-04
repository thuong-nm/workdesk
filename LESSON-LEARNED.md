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
