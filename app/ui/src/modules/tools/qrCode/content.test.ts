import { describe, expect, it } from 'vitest';
import { contentOf, meCardFields } from './content';

const fields = (text: string) => Object.fromEntries(contentOf(text).fields.map((f) => [f.key, f.value]));

describe('meCardFields', () => {
  it('reads KEY:value; fields with their escapes and quotes', () => {
    expect(meCardFields('T:WPA;S:a\\;b\\,c\\:d\\\\e;P:"quoted";;')).toEqual([
      ['T', 'WPA'],
      ['S', 'a;b,c:d\\e'],
      ['P', 'quoted'],
    ]);
    expect(meCardFields('S:no end')).toEqual([['S', 'no end']]);
    expect(meCardFields('')).toEqual([]);
  });
});

describe('contentOf', () => {
  it('reads a Wi-Fi network: name, security, password, hidden', () => {
    const wifi = contentOf('WIFI:S:Nhà\\;Tôi;T:WPA;P:p@ss\\:w\\\\rd;H:true;;');
    expect(wifi.kind).toBe('wifi');
    expect(wifi.link).toBeNull();
    expect(fields('WIFI:S:Nhà\\;Tôi;T:WPA;P:p@ss\\:w\\\\rd;H:true;;')).toEqual({ ssid: 'Nhà;Tôi', security: 'WPA', password: 'p@ss:w\\rd', hidden: 'true' });
    // An open network has no type, or "nopass", and no password.
    expect(fields('WIFI:T:nopass;S:Cafe;;')).toEqual({ ssid: 'Cafe', security: '' });
    expect(fields('wifi:S:Lobby;;')).toEqual({ ssid: 'Lobby', security: '' });
  });

  it('reads links, and opens only http and https', () => {
    expect(contentOf('https://example.com/a?b=c')).toEqual({ kind: 'url', fields: [{ key: 'website', value: 'https://example.com/a?b=c' }], link: 'https://example.com/a?b=c' });
    expect(contentOf('https://example.com/xin-chào?q=你好')).toEqual({
      kind: 'url',
      fields: [{ key: 'website', value: 'https://example.com/xin-chào?q=你好' }],
      link: 'https://example.com/xin-ch%C3%A0o?q=%E4%BD%A0%E5%A5%BD',
    });
    expect(contentOf('  HTTP://Example.com  ').link).toBe('http://example.com/');
    expect(contentOf('javascript:alert(1)')).toEqual({ kind: 'text', fields: [], link: null });
    expect(contentOf('https://example.com and more words').kind).toBe('text');
  });

  it('reads emails: mailto, MATMSG and a bare address', () => {
    expect(fields('mailto:an%40example.com?subject=Xin%20ch%C3%A0o&body=1+1&cc=b@example.com')).toEqual({
      to: 'an@example.com',
      cc: 'b@example.com',
      subject: 'Xin chào',
      body: '1+1',
    });
    expect(fields('MATMSG:TO:an@example.com;SUB:Hi;BODY:See you\\; soon;;')).toEqual({ to: 'an@example.com', subject: 'Hi', body: 'See you; soon' });
    expect(contentOf('an@example.com').kind).toBe('email');
  });

  it('reads phone numbers and text messages', () => {
    expect(contentOf('tel:+84%20912%20345%20678')).toEqual({ kind: 'phone', fields: [{ key: 'number', value: '+84 912 345 678' }], link: null });
    expect(fields('sms:+84912345678?body=Xin%20ch%C3%A0o')).toEqual({ number: '+84912345678', body: 'Xin chào' });
    expect(fields('sms:+1555;?body=hi')).toEqual({ number: '+1555', body: 'hi' });
    expect(fields('SMSTO:+1555:Call me: now')).toEqual({ number: '+1555', body: 'Call me: now' });
  });

  it('reads a place, and takes numbers that are no place for text', () => {
    expect(fields('geo:21.0285,105.8542?q=H%E1%BB%93%20G%C6%B0%C6%A1m')).toEqual({ latitude: '21.0285', longitude: '105.8542', query: 'Hồ Gươm' });
    expect(fields('geo:-33.8688,151.2093,58;crs=wgs84')).toEqual({ latitude: '-33.8688', longitude: '151.2093' });
    expect(contentOf('geo:200,10').kind).toBe('text');
    expect(contentOf('geo:abc').kind).toBe('text');
  });

  it('reads a vCard: folded lines, escapes, grouped and repeated properties', () => {
    const card = [
      'BEGIN:VCARD',
      'VERSION:3.0',
      'N:Nguyễn;An;;;',
      'FN:Nguyễn Văn An',
      'ORG:Công ty A\\, B;Phòng IT',
      'item1.TEL;TYPE=CELL:+84 912',
      'TEL;TYPE=WORK:+84 24',
      'EMAIL:an@example.com',
      'URL:https://example.com/',
      'ADR;TYPE=WORK:;;1 Tràng Tiền;Hà Nội;;;Việt Nam',
      'NOTE:a long note that goes',
      '  on the next line',
      'END:VCARD',
    ].join('\r\n');
    expect(contentOf(card)).toEqual({
      kind: 'contact',
      link: null,
      fields: [
        { key: 'name', value: 'Nguyễn Văn An' },
        { key: 'organization', value: 'Công ty A, B, Phòng IT' },
        { key: 'phone', value: '+84 912' },
        { key: 'phone', value: '+84 24' },
        { key: 'email', value: 'an@example.com' },
        { key: 'website', value: 'https://example.com/' },
        { key: 'address', value: '1 Tràng Tiền, Hà Nội, Việt Nam' },
      ],
    });
    // Without FN, the name comes from N (family;given).
    expect(fields('BEGIN:VCARD\nVERSION:4.0\nN:Doe;Jane;;;\nTEL:tel:+1-555\nEND:VCARD')).toEqual({ name: 'Jane Doe', phone: '+1-555' });
  });

  it('reads a MeCard', () => {
    expect(fields('MECARD:N:Doe,John;TEL:+1555;EMAIL:j@example.com;URL:https\\://example.com;;')).toEqual({
      name: 'John Doe',
      phone: '+1555',
      email: 'j@example.com',
      website: 'https://example.com',
    });
  });

  it('takes anything else for text', () => {
    expect(contentOf('Just some words.')).toEqual({ kind: 'text', fields: [], link: null });
    expect(contentOf('')).toEqual({ kind: 'text', fields: [], link: null });
  });
});
