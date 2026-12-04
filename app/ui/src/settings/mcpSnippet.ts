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

/** The `mcpServers` entry most apps read: claude_desktop_config.json, Grok Build's (Cursor's) mcp.json, Gemini CLI, … */
export function mcpServersConfig(mcp: AppInfo['mcp']): string {
  return JSON.stringify({ mcpServers: { workdesk: { command: mcp.command, args: mcp.args } } }, null, 2);
}

/** The `servers` entry of VS Code's mcp.json. */
export function vscodeConfig(mcp: AppInfo['mcp']): string {
  return JSON.stringify({ servers: { workdesk: { type: 'stdio', command: mcp.command, args: mcp.args } } }, null, 2);
}

/** The arguments on one line, quoted for the platform's shell where needed (for apps with a command and an arguments field). */
export function argsLine(mcp: AppInfo['mcp'], platform: AppInfo['platform']): string {
  return mcp.args.map((a) => quoteArg(a, platform)).join(' ');
}
