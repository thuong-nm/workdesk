//! End-to-end sync tests: the real client (`workdesk-core`: account client, sync engine, SQLite store; and the MCP
//! server as a child process) on several simulated machines — of one account, or of several accounts sharing projects
//! — against the real sync server (`workdesk-server`, in-process on a real port, with a real PostgreSQL database and a
//! fake Google).
//!
//! Every test starts with `let Some(cloud) = Cloud::start().await else { return };`: without PostgreSQL
//! (`TEST_DATABASE_URL`, else Docker) it prints `SKIPPED: …` and passes, unless `WORKDESK_TEST_REQUIRE_DB=1`.
//! One test binary, so one PostgreSQL container serves every test (each test gets its own database).
//!
//! Assertions go through the board API (what the UI and Claude see) and the sync endpoints, not raw SQL.
//!
//! Note: all machines of a test run in one process, so they share the process-wide hybrid logical clock; edits made
//! later in a test always carry a greater HLC. Clock skew between real computers is not simulated here (the clock's
//! rules for timestamps seen from elsewhere are tested in core: `sync/hlc.rs`, `tests/sync_stamping.rs`).

mod support;

mod board_sync;
mod conflicts;
mod first_sync;
mod isolation;
mod mcp;
mod membership;
mod move_to_project;
mod notes_sync;
mod offline;
mod random;
mod roles;
mod sharing;
mod sign_out;
mod task_details;
