// Prevents an additional console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // `workdesk --mcp`: run the MCP server on stdin/stdout instead of opening a window. AI apps are configured
    // with this binary's path, which stays the same across updates (DECISIONS.md, "MCP server path").
    if std::env::args_os().skip(1).any(|a| a == "--mcp") {
        if let Err(e) = workdesk_mcp::run_stdio(None) {
            eprintln!("workdesk --mcp: {e:#}");
            std::process::exit(1);
        }
        return;
    }
    workdesk_app_lib::run();
}
