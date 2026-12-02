import { describe, expect, it } from 'vitest';
import { claudeCodeCommand, claudeDesktopConfig, quoteArg } from './mcpSnippet';

describe('MCP snippets', () => {
  const mcp = { command: '/opt/Workdesk App/workdesk-mcp', args: ['--db', '/home/me/My Data/workdesk.db'] };

  it('quotes paths with spaces for the platform shell', () => {
    expect(quoteArg('/usr/bin/workdesk-mcp', 'linux')).toBe('/usr/bin/workdesk-mcp');
    expect(quoteArg('/opt/Workdesk App/x', 'macos')).toBe("'/opt/Workdesk App/x'");
    expect(quoteArg("it's", 'linux')).toBe(`'it'\\''s'`);
    expect(quoteArg('C:\\Program Files\\Workdesk\\workdesk-mcp.exe', 'windows')).toBe('"C:\\Program Files\\Workdesk\\workdesk-mcp.exe"');
    expect(quoteArg('C:\\Workdesk\\mcp.exe', 'windows')).toBe('C:\\Workdesk\\mcp.exe');
  });

  it('builds the Claude Code command', () => {
    expect(claudeCodeCommand(mcp, 'linux')).toBe("claude mcp add workdesk -- '/opt/Workdesk App/workdesk-mcp' --db '/home/me/My Data/workdesk.db'");
  });

  it('builds the claude_desktop_config.json entry (JSON handles the spaces)', () => {
    expect(JSON.parse(claudeDesktopConfig(mcp))).toEqual({ mcpServers: { workdesk: { command: mcp.command, args: mcp.args } } });
  });
});
