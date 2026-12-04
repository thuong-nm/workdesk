import { describe, expect, it } from 'vitest';
import { argsLine, claudeCodeCommand, mcpServersConfig, quoteArg, vscodeConfig } from './mcpSnippet';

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

  it('builds the mcpServers entry of Claude Desktop and Cursor (JSON handles the spaces)', () => {
    expect(JSON.parse(mcpServersConfig(mcp))).toEqual({ mcpServers: { workdesk: { command: mcp.command, args: mcp.args } } });
  });

  it("builds the servers entry of VS Code's mcp.json", () => {
    expect(JSON.parse(vscodeConfig(mcp))).toEqual({ servers: { workdesk: { type: 'stdio', command: mcp.command, args: mcp.args } } });
  });

  it('puts the arguments on one line for apps with an arguments field', () => {
    expect(argsLine({ command: 'workdesk', args: ['--mcp'] }, 'windows')).toBe('--mcp');
    expect(argsLine(mcp, 'linux')).toBe("--db '/home/me/My Data/workdesk.db'");
    expect(argsLine(mcp, 'windows')).toBe('--db "/home/me/My Data/workdesk.db"');
  });
});
