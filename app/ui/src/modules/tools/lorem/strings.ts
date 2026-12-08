// The Lorem Ipsum tool's text. `vi` and `zh` have the shape of `en`; ../strings.ts gathers them into `S.tool`.

export const en = {
  name: 'Lorem Ipsum',
  description: 'Makes placeholder text by words, sentences or paragraphs.',
  count: 'How many',
  unit: 'Counted in',
  words: 'Words',
  sentences: 'Sentences',
  paragraphs: 'Paragraphs',
  classic: 'Start with “Lorem ipsum dolor sit amet”',
  generate: 'Generate',
  output: 'Text',
};

export const vi: typeof en = {
  name: 'Lorem Ipsum',
  description: 'Tạo văn bản giữ chỗ theo số từ, câu hoặc đoạn.',
  count: 'Số lượng',
  unit: 'Tính theo',
  words: 'Từ',
  sentences: 'Câu',
  paragraphs: 'Đoạn',
  classic: 'Mở đầu bằng “Lorem ipsum dolor sit amet”',
  generate: 'Tạo',
  output: 'Văn bản',
};

export const zh: typeof en = {
  name: 'Lorem Ipsum',
  description: '按单词、句子或段落生成占位文本。',
  count: '数量',
  unit: '单位',
  words: '单词',
  sentences: '句子',
  paragraphs: '段落',
  classic: '以“Lorem ipsum dolor sit amet”开头',
  generate: '生成',
  output: '文本',
};
