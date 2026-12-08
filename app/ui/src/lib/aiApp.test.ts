import { describe, expect, it } from 'vitest';
import { aiApp } from './aiApp';

describe('aiApp', () => {
  it('knows the names the MCP server signs with', () => {
    expect(aiApp('Claude')).toBe('claude');
    expect(aiApp('Gemini CLI')).toBe('gemini');
    expect(aiApp('Codex')).toBe('openai');
  });

  it('ignores case and spacing, and knows ChatGPT under the names it may send', () => {
    expect(aiApp('  claude ')).toBe('claude');
    expect(aiApp('gemini   cli')).toBe('gemini');
    expect(aiApp('Gemini')).toBe('gemini');
    expect(aiApp('ChatGPT')).toBe('openai');
    expect(aiApp('openai-mcp')).toBe('openai');
  });

  it('leaves people and other apps alone', () => {
    expect(aiApp('')).toBeNull();
    expect(aiApp('Đặng Thuỳ Trâm')).toBeNull();
    expect(aiApp('Claude Monet')).toBeNull();
    expect(aiApp('Geminiano')).toBeNull();
    expect(aiApp('Cursor')).toBeNull();
    expect(aiApp('VS Code')).toBeNull();
  });

  it('never marks a member of the board, whatever their name', () => {
    expect(aiApp('Claude', 'person-1')).toBeNull();
    expect(aiApp('Codex', 'person-2')).toBeNull();
  });
});
