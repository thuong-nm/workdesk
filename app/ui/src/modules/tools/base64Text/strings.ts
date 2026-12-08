// The Base64 Text tool's text. `vi` and `zh` have the shape of `en`; ../strings.ts gathers them into `S.tool`.

export const en = {
  name: 'Base64 Text',
  description: 'Encodes text to base64 and decodes it back (UTF-8, standard or URL-safe).',
  urlSafe: 'URL-safe (- and _, no padding)',
  encodePlaceholder: 'Type or paste text…',
  decodePlaceholder: 'Paste base64…',
  decodeHint: 'Standard and URL-safe base64 both work; spaces and line breaks are ignored.',
  errors: {
    badChar: (char: string) => `“${char}” is not base64. Base64 uses A–Z, a–z, 0–9, + and / (or - and _), with = at the end.`,
    badLength: 'The base64 is cut off: its last group has one character too many or too few.',
    notText: 'This base64 holds binary data (a picture or another file), not UTF-8 text.',
  },
};

export const vi: typeof en = {
  name: 'Base64 văn bản',
  description: 'Mã hóa văn bản sang base64 và giải mã ngược lại (UTF-8, chuẩn hoặc an toàn cho URL).',
  urlSafe: 'An toàn cho URL (- và _, không padding)',
  encodePlaceholder: 'Gõ hoặc dán văn bản…',
  decodePlaceholder: 'Dán base64…',
  decodeHint: 'Nhận cả base64 chuẩn lẫn base64 an toàn cho URL; bỏ qua dấu cách và xuống dòng.',
  errors: {
    badChar: (char: string) => `“${char}” không phải ký tự base64. Base64 dùng A–Z, a–z, 0–9, + và / (hoặc - và _), có thể có = ở cuối.`,
    badLength: 'Chuỗi base64 bị cắt dở: nhóm cuối thừa hoặc thiếu một ký tự.',
    notText: 'Base64 này chứa dữ liệu nhị phân (ảnh hoặc file khác), không phải văn bản UTF-8.',
  },
};

export const zh: typeof en = {
  name: 'Base64 文本',
  description: '把文本编码为 base64，或解码回文本（UTF-8，标准或 URL 安全）。',
  urlSafe: 'URL 安全（- 和 _，无填充）',
  encodePlaceholder: '输入或粘贴文本…',
  decodePlaceholder: '粘贴 base64…',
  decodeHint: '标准 base64 和 URL 安全的 base64 都可以；空格和换行会被忽略。',
  errors: {
    badChar: (char: string) => `“${char}”不是 base64 字符。Base64 使用 A–Z、a–z、0–9、+ 和 /（或 - 和 _），末尾可以有 =。`,
    badLength: 'base64 被截断了：最后一组多了或少了一个字符。',
    notText: '这段 base64 是二进制数据（图片或其他文件），不是 UTF-8 文本。',
  },
};
