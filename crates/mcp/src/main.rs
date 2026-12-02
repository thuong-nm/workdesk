//! `workdesk-mcp`: the Workdesk MCP server on stdio (development build; the installed app runs the same
//! server as `workdesk --mcp`). Logs go to stderr; `RUST_LOG` sets the level, `WORKDESK_DB` the database.

fn main() -> anyhow::Result<()> {
    workdesk_mcp::run_stdio(None)
}
