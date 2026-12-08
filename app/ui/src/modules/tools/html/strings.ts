// The HTML tool's text. `vi` and `zh` have the shape of `en`; ../strings.ts gathers them into `S.tool`.

export const en = {
  name: 'HTML',
  description: 'Encodes text as HTML entities and decodes entities back to text.',
  characters: 'Characters',
  basic: 'Only & < > " \'',
  all: 'Also non-ASCII',
  encodePlaceholder: 'Type or paste text or HTML…',
  decodePlaceholder: 'Paste HTML with entities…',
  basicHint: 'Encodes the five characters that can break HTML; everything else stays as it is.',
  allHint: 'Also writes every character beyond ASCII as a numeric entity (é → &#xE9;), for pages or mail that may lose them.',
  decodeHint: 'Decodes every named entity HTML knows (&eacute;, &nbsp;…) and numeric ones; tags stay as text.',
  unknown: (list: string) => `Not HTML entities, left as written: ${list}.`,
};

export const vi: typeof en = {
  name: 'HTML',
  description: 'Mã hóa văn bản thành entity HTML và giải mã entity về lại văn bản.',
  characters: 'Ký tự',
  basic: 'Chỉ & < > " \'',
  all: 'Cả ký tự ngoài ASCII',
  encodePlaceholder: 'Gõ hoặc dán văn bản, HTML…',
  decodePlaceholder: 'Dán HTML có entity…',
  basicHint: 'Mã hóa năm ký tự có thể làm hỏng HTML; mọi thứ khác giữ nguyên.',
  allHint: 'Ghi thêm mọi ký tự ngoài ASCII thành entity dạng số (é → &#xE9;), cho trang web hay email có thể làm mất chúng.',
  decodeHint: 'Giải mã mọi entity có tên mà HTML biết (&eacute;, &nbsp;…) và entity dạng số; thẻ HTML giữ nguyên dạng chữ.',
  unknown: (list: string) => `Không phải entity HTML, giữ nguyên: ${list}.`,
};

export const zh: typeof en = {
  name: 'HTML',
  description: '把文本编码为 HTML 实体，或把实体解码为文本。',
  characters: '字符',
  basic: '只编码 & < > " \'',
  all: '也编码非 ASCII',
  encodePlaceholder: '输入或粘贴文本或 HTML…',
  decodePlaceholder: '粘贴带实体的 HTML…',
  basicHint: '只编码可能破坏 HTML 的五个字符，其余保持原样。',
  allHint: '把 ASCII 以外的每个字符也写成数字实体（é → &#xE9;），适合可能丢失这些字符的网页或邮件。',
  decodeHint: '解码 HTML 认识的所有命名实体（&eacute;、&nbsp;…）和数字实体；标签保持为文本。',
  unknown: (list: string) => `这些不是 HTML 实体，已保持原样：${list}。`,
};
