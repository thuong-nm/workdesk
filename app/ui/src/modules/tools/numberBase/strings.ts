// The Number Base tool's text. `vi` and `zh` have the shape of `en`; ../strings.ts gathers them into `S.tool`.

export const en = {
  name: 'Number Base',
  description: 'Writes a number in binary, octal, decimal, hexadecimal or any base from 2 to 36.',
  inputBase: 'Input in',
  binary: 'Binary',
  octal: 'Octal',
  decimal: 'Decimal',
  hex: 'Hexadecimal',
  other: 'Other',
  otherBase: 'Other base',
  baseN: (base: number) => `Base ${base}`,
  group: 'Group digits',
  upper: 'Upper-case letters',
  placeholder: 'Type or paste a whole number…',
  hint: 'Spaces and _ may separate digits; a minus sign and the 0b, 0o and 0x prefixes work.',
  readAs: (base: number, prefix: string) => `Read in base ${base}, as the ${prefix} prefix says.`,
  bits: (n: number) => (n === 1 ? '1 bit' : `${n} bits`),
  results: 'The number in other bases',
  twos: 'Two’s complement',
  width: 'Bits',
  signed: 'Signed',
  unsigned: 'Unsigned',
  doesNotFit: (width: number, min: string, maxSigned: string, max: string) =>
    `This number doesn’t fit in ${width} bits, which hold ${min} to ${maxSigned} signed, or 0 to ${max} unsigned. Choose more bits.`,
  errors: {
    badDigit: (char: string, base: number, digits: string) =>
      `“${char}” is not a digit in base ${base}, which uses ${digits}. Spaces and _ may separate digits.`,
    noDigits: 'There are no digits after the sign or the prefix.',
  },
};

export const vi: typeof en = {
  name: 'Hệ cơ số',
  description: 'Viết một số ở hệ nhị phân, bát phân, thập phân, thập lục phân hoặc cơ số bất kỳ từ 2 đến 36.',
  inputBase: 'Đầu vào ở hệ',
  binary: 'Nhị phân',
  octal: 'Bát phân',
  decimal: 'Thập phân',
  hex: 'Thập lục phân',
  other: 'Khác',
  otherBase: 'Cơ số khác',
  baseN: (base: number) => `Cơ số ${base}`,
  group: 'Nhóm chữ số',
  upper: 'Chữ cái in hoa',
  placeholder: 'Gõ hoặc dán một số nguyên…',
  hint: 'Có thể tách chữ số bằng dấu cách hoặc _; nhận cả dấu trừ và các tiền tố 0b, 0o, 0x.',
  readAs: (base: number, prefix: string) => `Đọc theo cơ số ${base}, như tiền tố ${prefix} cho biết.`,
  bits: (n: number) => `${n} bit`,
  results: 'Số này ở các cơ số khác',
  twos: 'Bù hai',
  width: 'Số bit',
  signed: 'Có dấu',
  unsigned: 'Không dấu',
  doesNotFit: (width: number, min: string, maxSigned: string, max: string) =>
    `Số này không vừa ${width} bit: ${width} bit chứa được từ ${min} đến ${maxSigned} nếu có dấu, hoặc từ 0 đến ${max} nếu không dấu. Hãy chọn nhiều bit hơn.`,
  errors: {
    badDigit: (char: string, base: number, digits: string) =>
      `“${char}” không phải chữ số của cơ số ${base}, vốn dùng ${digits}. Có thể tách chữ số bằng dấu cách hoặc _.`,
    noDigits: 'Không có chữ số nào sau dấu hoặc tiền tố.',
  },
};

export const zh: typeof en = {
  name: '进制转换',
  description: '把数字写成二进制、八进制、十进制、十六进制或 2 到 36 之间的任意进制。',
  inputBase: '输入进制',
  binary: '二进制',
  octal: '八进制',
  decimal: '十进制',
  hex: '十六进制',
  other: '其他',
  otherBase: '其他进制',
  baseN: (base: number) => `${base} 进制`,
  group: '数字分组',
  upper: '字母大写',
  placeholder: '输入或粘贴一个整数…',
  hint: '数字之间可以用空格或 _ 分隔；支持负号以及 0b、0o、0x 前缀。',
  readAs: (base: number, prefix: string) => `按 ${prefix} 前缀以 ${base} 进制读取。`,
  bits: (n: number) => `${n} 位`,
  results: '这个数在其他进制下的写法',
  twos: '二进制补码',
  width: '位宽',
  signed: '有符号',
  unsigned: '无符号',
  doesNotFit: (width: number, min: string, maxSigned: string, max: string) =>
    `这个数放不进 ${width} 位：${width} 位有符号可表示 ${min} 到 ${maxSigned}，无符号可表示 0 到 ${max}。请选择更大的位宽。`,
  errors: {
    badDigit: (char: string, base: number, digits: string) =>
      `“${char}”不是 ${base} 进制的数字，${base} 进制使用 ${digits}。数字之间可以用空格或 _ 分隔。`,
    noDigits: '符号或前缀后面没有数字。',
  },
};
