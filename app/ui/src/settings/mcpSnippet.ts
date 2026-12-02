import type { AppInfo } from '@/lib/api';

/**
 * Quotes one argument for the user's shell when it needs it (spaces, quotes, shell characters).
 * Windows (cmd / PowerShell): double quotes. macOS / Linux: single quotes.
 */
export function quoteArg(arg: string, platform: AppInfo['platform']): string {
  if (arg === '') return platform === 'windows' ? '""' : "''";
  if (platform === 'windows') {
    return /[\s"&|<>^()]/.test(arg) ? `"${arg.replace(/"/g, '\\"')}"` : arg;
  }
  return /[^\w@%+=:,./-]/.test(arg) ? `'${arg.replace(/'/g, `'\\''`)}'` : arg;
}

/** `claude mcp add workdesk -- <command> <args…>` for Claude Code. */
export function claudeCodeCommand(mcp: AppInfo['mcp'], platform: AppInfo['platform']): string {
  return ['claude', 'mcp', 'add', 'workdesk', '--', mcp.command, ...mcp.args].map((a, i) => (i < 5 ? a : quoteArg(a, platform))).join(' ');
}

/** The `mcpServers` entry for claude_desktop_config.json. */
export function claudeDesktopConfig(mcp: AppInfo['mcp']): string {
  return JSON.stringify({ mcpServers: { workdesk: { command: mcp.command, args: mcp.args } } }, null, 2);
}
