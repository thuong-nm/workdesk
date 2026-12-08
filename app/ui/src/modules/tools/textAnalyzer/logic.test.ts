import { describe, expect, it } from 'vitest';
import { removeAccents, splitWords, textStats, transformText, type Transform } from './logic';

const run = (text: string, kind: Transform) => transformText(text, kind, 'vi');

describe('counting', () => {
  it('counts an ASCII text', () => {
    expect(textStats('Hello world. How are you?\n\nFine, thanks!', 'en')).toEqual({
      characters: 40,
      charactersNoSpaces: 33,
      words: 7,
      lines: 3,
      sentences: 3,
      paragraphs: 2,
      bytes: 40,
    });
  });

  it('counts characters as the eye sees them', () => {
    const decomposed = 'Vie\u0323\u0302t'; // "Việt" typed as letters + combining accents
    expect(textStats(decomposed).characters).toBe(4);
    expect(textStats('a\r\nb').characters).toBe(3);
    expect(textStats('a\r\nb').charactersNoSpaces).toBe(2);
    expect(textStats('\u{1F1FB}\u{1F1F3} ok').characters).toBe(4); // a flag is one character
    expect(textStats('\u{1F469}\u200d\u{1F4BB} x').characters).toBe(3); // so is an emoji joined by a ZWJ
    expect(textStats('a\u00a0b\u3000c').charactersNoSpaces).toBe(3);
  });

  it('counts Vietnamese words and UTF-8 bytes', () => {
    const s = textStats('Xin chào thế giới', 'vi');
    expect(s.words).toBe(4);
    expect(s.bytes).toBe(22);
  });

  it('gives zeros for an empty text', () => {
    expect(textStats('')).toEqual({ characters: 0, charactersNoSpaces: 0, words: 0, lines: 0, sentences: 0, paragraphs: 0, bytes: 0 });
  });
});

describe('changing case', () => {
  it('upper, lower, title and sentence case', () => {
    expect(run('Đường phố', 'upper')).toBe('ĐƯỜNG PHỐ');
    expect(run('ĐƯỜNG Phố', 'lower')).toBe('đường phố');
    expect(run("don't STOP me-now, đường phố", 'title')).toBe("Don't Stop Me-Now, Đường Phố");
    expect(run('HELLO WORLD. how ARE you? "fine." thanks\nnew line', 'sentence')).toBe('Hello world. How are you? "Fine." Thanks\nNew line');
  });

  it('splits identifiers and phrases into words', () => {
    expect(splitWords('XMLHttpRequest')).toEqual(['XML', 'Http', 'Request']);
    expect(splitWords('userID')).toEqual(['user', 'ID']);
    expect(splitWords('md5Hash base64_text')).toEqual(['md5', 'Hash', 'base64', 'text']);
    expect(splitWords('HTML5Parser')).toEqual(['HTML5', 'Parser']);
    expect(splitWords("  don't-stop__now ")).toEqual(['dont', 'stop', 'now']);
  });

  it('writes identifiers line by line', () => {
    const text = 'user id\nXMLHttpRequest\n\nTên khách hàng';
    expect(run(text, 'camel')).toBe('userId\nxmlHttpRequest\n\ntênKháchHàng');
    expect(run(text, 'pascal')).toBe('UserId\nXmlHttpRequest\n\nTênKháchHàng');
    expect(run(text, 'snake')).toBe('user_id\nxml_http_request\n\ntên_khách_hàng');
    expect(run(text, 'constant')).toBe('USER_ID\nXML_HTTP_REQUEST\n\nTÊN_KHÁCH_HÀNG');
    expect(run(text, 'kebab')).toBe('user-id\nxml-http-request\n\ntên-khách-hàng');
  });
});

describe('accents and slugs', () => {
  it('removes Vietnamese and other accents, keeping what other scripts need', () => {
    expect(removeAccents('Tiếng Việt: Đường, ưu đãi')).toBe('Tieng Viet: Duong, uu dai');
    expect(removeAccents('Crème brûlée, Łódź, Ørsted')).toBe('Creme brulee, Lodz, Orsted');
    expect(removeAccents('Hue\u0301')).toBe('Hue');
    expect(removeAccents('中文 ไทย')).toBe('中文 ไทย');
  });

  it('makes slugs line by line', () => {
    expect(run('  Hướng dẫn: Cài đặt Workdesk 1.8!  \nCrème brûlée', 'slug')).toBe('huong-dan-cai-dat-workdesk-1-8\ncreme-brulee');
  });
});

describe('lines', () => {
  it('sorts A→Z and Z→A, numbers by value, keeping a final line break at the end', () => {
    expect(run('item 10\nÁnh\nitem 2\nan\nbình\n', 'sortAz')).toBe('an\nÁnh\nbình\nitem 2\nitem 10\n');
    expect(run('b\na\nc', 'sortZa')).toBe('c\nb\na');
  });

  it('reverses, dedupes, drops empty lines and trims', () => {
    expect(run('1\n2\n3', 'reverse')).toBe('3\n2\n1');
    expect(run('a\nb\na\nA\nb', 'dedupe')).toBe('a\nb\nA');
    expect(run('a\n\n  \nb\r\n', 'removeEmpty')).toBe('a\nb\n');
    expect(run('  a \n\tb\t', 'trimLines')).toBe('a\nb');
    expect(run('', 'reverse')).toBe('');
  });
});
