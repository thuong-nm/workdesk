//! Who is calling: the AI app that started this server, from the `clientInfo` it sent when it connected (D111).
//! Task updates added through MCP are signed with that app's name, so the timeline shows where an entry came from.

use rmcp::model::Implementation;
use rmcp::{Peer, RoleServer};

/// The author of an update when the app didn't say who it is.
const UNKNOWN_CLIENT: &str = "AI";

/// At most this many characters of a name the app chose itself.
const MAX_AUTHOR_CHARS: usize = 40;

/// Apps whose `clientInfo.name` is a technical id, and the name the timeline shows instead. Matched on the
/// lower-cased name; the first entry that matches wins, so `cursor-vscode` is Cursor, not VS Code. Every Claude app
/// signs as "Claude", as updates have since 0.1.0. The names are the ones each app was seen to send (its source code
/// or server logs, 2026-12); an app missing here signs with its own title or name.
const KNOWN_CLIENTS: &[(Match, &str)] = &[
    // Claude Code and the Cowork / Code tabs of Claude Desktop: `claude-code`; its Chat: `claude-ai`, or a connection
    // of its own named `local-agent-mode-<server key>`.
    (Match::Prefix("claude"), "Claude"),
    (Match::Prefix("local-agent-mode-"), "Claude"),
    // Cursor (renamed Grok Build in 2026-11) sends `cursor-vscode`; it must come before the VS Code entries. A
    // prefix, not "contains": `precursor-agent` is not Cursor.
    (Match::Prefix("cursor"), "Cursor"),
    (Match::Prefix("windsurf"), "Windsurf"),
    (Match::Prefix("gemini"), "Gemini CLI"),
    (Match::Prefix("codex"), "Codex"),
    (Match::Exact("visual studio code"), "VS Code"),
    (Match::Exact("visual studio code - insiders"), "VS Code"),
    (Match::Exact("visual-studio-code"), "VS Code"),
    (Match::Exact("code - oss"), "VS Code"),
    (Match::Exact("zed"), "Zed"),
    (Match::Exact("cline"), "Cline"),
    (Match::Exact("@cline/core"), "Cline"),
];

enum Match {
    Exact(&'static str),
    Prefix(&'static str),
}

impl Match {
    fn matches(&self, name: &str) -> bool {
        match self {
            Match::Exact(s) => name == *s,
            Match::Prefix(s) => name.starts_with(s),
        }
    }
}

/// The name updates from this connection are signed with (see [`author_for`]).
pub(crate) fn author(peer: &Peer<RoleServer>) -> String {
    author_for(peer.peer_info().as_deref().map(|info| &info.client_info))
}

/// A known app's display name ([`KNOWN_CLIENTS`]); else the app's own `title`, else its `name`, with control
/// characters dropped, spaces collapsed and cut to [`MAX_AUTHOR_CHARS`]; else "AI".
pub(crate) fn author_for(client: Option<&Implementation>) -> String {
    let Some(client) = client else {
        return UNKNOWN_CLIENT.into();
    };
    let name = clean(&client.name);
    let key = name.to_lowercase();
    if let Some((_, display)) = KNOWN_CLIENTS.iter().find(|(m, _)| m.matches(&key)) {
        return (*display).into();
    }
    let title = client.title.as_deref().map(clean).unwrap_or_default();
    [title, name]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or_else(|| UNKNOWN_CLIENT.into())
}

/// One line of at most [`MAX_AUTHOR_CHARS`] characters, without control characters or runs of spaces.
fn clean(s: &str) -> String {
    let line: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<&str> = line.split_whitespace().collect();
    words
        .join(" ")
        .chars()
        .take(MAX_AUTHOR_CHARS)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(name: &str, title: Option<&str>) -> Implementation {
        let mut c = Implementation::new(name, "1.0");
        c.title = title.map(Into::into);
        c
    }

    fn author_of(name: &str) -> String {
        author_for(Some(&client(name, None)))
    }

    #[test]
    fn every_claude_app_signs_as_claude() {
        assert_eq!(author_of("claude-code"), "Claude");
        assert_eq!(author_of("claude-ai"), "Claude");
        assert_eq!(author_of("local-agent-mode-workdesk"), "Claude");
        assert_eq!(
            author_for(Some(&client("claude-code", Some("Claude Code")))),
            "Claude"
        );
    }

    #[test]
    fn known_apps_get_their_display_name() {
        assert_eq!(author_of("cursor-vscode"), "Cursor");
        assert_eq!(author_of("Visual Studio Code"), "VS Code");
        assert_eq!(author_of("Visual Studio Code - Insiders"), "VS Code");
        assert_eq!(author_of("gemini-cli-mcp-client"), "Gemini CLI");
        assert_eq!(author_of("codex-mcp-client"), "Codex");
        assert_eq!(author_of("Zed"), "Zed");
        assert_eq!(author_of("windsurf-client"), "Windsurf");
        assert_eq!(author_of("Code - OSS"), "VS Code");
        assert_eq!(author_of("Cline"), "Cline");
        assert_eq!(author_of("@cline/core"), "Cline");
        // Codex sends the title "Codex" too; a known name wins over the title either way.
        assert_eq!(
            author_for(Some(&client("codex-mcp-client", Some("Codex")))),
            "Codex"
        );
    }

    #[test]
    fn other_apps_sign_with_their_title_else_their_name() {
        assert_eq!(
            author_for(Some(&client("acme-agent", Some("Acme Agent")))),
            "Acme Agent"
        );
        assert_eq!(author_of("acme-agent"), "acme-agent");
        assert_eq!(
            author_for(Some(&client("acme-agent", Some("  ")))),
            "acme-agent"
        );
        // "zed" only as the whole name, Cursor and Windsurf only at the start: an app whose name merely contains
        // one keeps its own.
        assert_eq!(author_of("optimized-agent"), "optimized-agent");
        assert_eq!(author_of("precursor-agent"), "precursor-agent");
        assert_eq!(author_of("my-windsurf-tools"), "my-windsurf-tools");
    }

    #[test]
    fn names_are_one_short_line() {
        assert_eq!(author_of("  my\n\tagent\u{7}  "), "my agent");
        let long = "a".repeat(100);
        assert_eq!(author_of(&long).chars().count(), MAX_AUTHOR_CHARS);
        assert_eq!(author_of(&format!("{} b", "a".repeat(39))), "a".repeat(39));
    }

    #[test]
    fn no_name_signs_as_ai() {
        assert_eq!(author_for(None), "AI");
        assert_eq!(author_of(""), "AI");
        assert_eq!(author_of(" \n "), "AI");
    }
}
