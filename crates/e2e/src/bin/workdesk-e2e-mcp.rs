//! The Workdesk MCP server on stdio, for the end-to-end tests: the same `main` as `crates/mcp/src/main.rs` (and the
//! app's `workdesk --mcp`). It follows the active profile: `WORKDESK_DB` names the local database, and the data
//! folder around it holds `profile.json` and `accounts/<user id>/workdesk.db`.

fn main() -> anyhow::Result<()> {
    workdesk_mcp::run_stdio(None)
}
