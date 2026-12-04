import { describe, expect, it } from 'vitest';
import { S } from '@/lib/strings';
import { displayTitle, noteSnippet, noteTime, safeFileName, sortNotes, stripMarkdown } from './text';
import type { Note } from '@/lib/api';

describe('note text helpers', () => {
  it('strips Markdown to plain text for the list', () => {
    const md = [
      '## Việc cần làm',
      '- [x] Chốt **bản phát hành** 0.2',
      '- [ ] Gửi [biên bản](https://example.com/x) cho _chị Lan_',
      '> Trích dẫn',
      '```bash',
      'git tag v0.2.0',
      '```',
      '| a | b |',
      '|---|---|',
      '| 1 | 2 |',
      '![sơ đồ](diagram.png) <b>raw</b> `code`',
    ].join('\n');
    expect(stripMarkdown(md)).toBe('Việc cần làm Chốt bản phát hành 0.2 Gửi biên bản cho chị Lan Trích dẫn git tag v0.2.0 a b 1 2 sơ đồ raw code');
  });

  it('skips a first line that repeats the title, and shortens long text', () => {
    expect(noteSnippet('# Họp tuần\n\nCó mặt: An.', 'Họp tuần')).toBe('Có mặt: An.');
    expect(noteSnippet('Họp tuần rồi', 'Họp tuần')).toBe('Họp tuần rồi');
    const long = noteSnippet('word '.repeat(100), 'x', 20);
    expect(long).toHaveLength(20);
    expect(long.endsWith('…')).toBe(true);
  });

  it('says when a note was edited like a person would', () => {
    const now = new Date(2026, 11, 3, 15, 0).getTime();
    const at = (d: number, h: number, m = 0) => new Date(2026, 11, d, h, m).getTime();
    expect(noteTime(now - 10_000, now)).toBe('just now');
    expect(noteTime(now - 5 * 60_000, now)).toBe('5 min ago');
    expect(noteTime(at(3, 9), now)).toBe('6 h ago');
    expect(noteTime(at(2, 23, 30), now)).toBe('Yesterday');
    expect(noteTime(at(2, 8), now)).toBe('Yesterday');
    expect(noteTime(at(1, 8), now)).toBe('1 Dec');
    expect(noteTime(new Date(2025, 2, 14).getTime(), now)).toBe('14 Mar 2025');
    expect(S.notes.edited('Yesterday')).toBe('Edited yesterday');
    expect(S.notes.edited('5 min ago')).toBe('Edited 5 min ago');
  });

  it('makes a file name every system accepts', () => {
    expect(safeFileName('Họp tuần: 2/12?')).toBe('Họp tuần- 2-12-');
    expect(safeFileName('  ..notes..  ')).toBe('notes');
    expect(safeFileName('a\tb\u0007c')).toBe('a bc');
    expect(safeFileName('CON')).toBe('CON_');
    expect(safeFileName('   ')).toBe('Untitled');
    expect(safeFileName('x'.repeat(300))).toHaveLength(120);
    expect(displayTitle('  ')).toBe('Untitled');
  });

  it('orders pinned notes first, then the most recently edited', () => {
    const n = (id: string, pinned: boolean, updatedAt: number) => ({ id, pinned, updatedAt }) as Note;
    expect(sortNotes([n('a', false, 5), n('b', true, 1), n('c', false, 9), n('d', true, 3)]).map((x) => x.id)).toEqual(['d', 'b', 'c', 'a']);
  });

  it('the sign-in import question mentions notes', () => {
    expect(S.account.importDetail({ tasks: 2, notes: 3, drawings: 0, columns: 1, types: 0, people: 0 })).toBe('This computer has 2 tasks, 3 notes and 1 column.');
    expect(S.account.importDetail({ tasks: 0, notes: 1, drawings: 0, columns: 0, types: 0, people: 0 })).toBe('This computer has 1 note.');
  });
});
