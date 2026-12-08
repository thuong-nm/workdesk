// Which AI app an author's name stands for (DECISIONS D129), so the UI can put the app's mark beside it. The names
// are the ones the MCP server signs a task, an update or a column change with (crates/mcp/src/client.rs, D111).

/** An AI app with a mark of its own in the UI; `openai` (Codex, ChatGPT) gets a generic hand-drawn one. */
export type AiApp = 'claude' | 'gemini' | 'openai';

/**
 * The AI app behind the author `name`, or null for a person. `person` is the author's person on the board, when
 * known: an AI app never has one (core's `actor`, D122), so a member who is called "Claude" keeps their own picture.
 */
export function aiApp(name: string, person = ''): AiApp | null {
  if (person) return null;
  const key = name.split(/\s+/).filter(Boolean).join(' ').toLowerCase();
  if (key === 'claude') return 'claude';
  if (key === 'gemini' || key.startsWith('gemini ')) return 'gemini';
  if (key === 'codex' || key === 'chatgpt' || key.startsWith('openai')) return 'openai';
  return null;
}
