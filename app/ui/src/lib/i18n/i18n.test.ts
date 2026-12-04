import { afterEach, describe, expect, it } from 'vitest';
import { en, S } from '@/lib/strings';
import { localeFor } from '@/stores/locale';
import { applyLocale, dateLocale, matchLocale } from '.';

describe('the language System picks', () => {
  it('is the first of the computer’s languages that Workdesk has', () => {
    expect(matchLocale(['vi-VN', 'en'])).toBe('vi');
    expect(matchLocale(['fr-FR', 'zh-TW', 'en'])).toBe('zh-CN');
    expect(matchLocale(['en-GB', 'vi'])).toBe('en');
    expect(matchLocale(['ZH_hans'])).toBe('zh-CN');
  });

  it('falls back to English', () => {
    expect(matchLocale(['fr-FR', 'de'])).toBe('en');
    expect(matchLocale([])).toBe('en');
  });

  it('is overridden by a language chosen in Settings', () => {
    expect(localeFor('system', ['vi'])).toBe('vi');
    expect(localeFor('zh-CN', ['vi'])).toBe('zh-CN');
  });
});

describe('switching the language', () => {
  afterEach(() => applyLocale('en'));

  it('swaps the text behind S, plurals and dates included, and back', () => {
    applyLocale('vi');
    expect(S.board.title).toBe('Bảng');
    expect(S.notes.edited('Hôm qua')).toBe('Đã sửa hôm qua');
    expect(dateLocale()).toBe('vi');

    applyLocale('zh-CN');
    expect(S.notes.count(3)).toBe('3 条笔记');
    expect(S.account.importDetail({ tasks: 2, notes: 1, drawings: 0, columns: 0, types: 0, people: 3 })).toBe(
      '这台电脑上有 2 个任务、1 条笔记和 3 位人员。',
    );

    applyLocale('en');
    expect(S.board.title).toBe(en.board.title);
    expect(S.notes.count(1)).toBe('1 note');
    // English keeps the computer's regional date format.
    expect(dateLocale()).toBeUndefined();
  });
});
