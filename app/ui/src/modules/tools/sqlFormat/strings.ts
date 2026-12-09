// The SQL Formatter tool's text. `vi` and `zh` have the shape of `en`; ../strings.ts gathers them into `S.tool`.

export const en = {
  name: 'SQL Formatter',
  description: 'Formats SQL for your database: keyword case, indent, one clause per line.',
  dialect: 'Dialect',
  standard: 'Standard SQL',
  keywords: 'Keywords',
  upper: 'UPPER',
  lower: 'lower',
  preserve: 'As written',
  indent: 'Indent',
  spaces: (n: number) => `${n} spaces`,
  tab: 'Tab',
  blankLines: 'Blank lines between statements',
  placeholder: 'Paste SQL here…',
  hint: 'Keywords, data types and the dialect’s functions take the chosen case; names stay as written.',
  formatting: 'Formatting…',
  errors: {
    unexpectedChar: (found: string, dialect: string) =>
      `“${found}” isn’t read here in ${dialect}. Is the dialect right? Quotes and symbols differ between databases: backticks are MySQL’s and BigQuery’s, [brackets] SQL Server’s, $1 PostgreSQL’s.`,
    unclosedQuote: (quote: string) => `This ${quote} opens a string or a name that is never closed. Add the closing one.`,
    unexpectedToken: (found: string, dialect: string) =>
      `“${found}” doesn’t fit here. Check the brackets and commas before it, and that ${dialect} is the right dialect.`,
    unexpectedEnd: 'The SQL stops in the middle of a statement: a closing bracket, an END or the rest of an expression is missing.',
    invalid: (dialect: string) => `This isn’t SQL that ${dialect} reads. Check the brackets, and that the dialect is the right one.`,
    failed: (message: string) => `The SQL could not be formatted: ${message}`,
  },
};

export const vi: typeof en = {
  name: 'Định dạng SQL',
  description: 'Định dạng SQL theo loại cơ sở dữ liệu: chữ hoa/thường cho từ khóa, thụt lề, mỗi mệnh đề một dòng.',
  dialect: 'Phương ngữ',
  standard: 'SQL chuẩn',
  keywords: 'Từ khóa',
  upper: 'HOA',
  lower: 'thường',
  preserve: 'Giữ như cũ',
  indent: 'Thụt lề',
  spaces: (n: number) => `${n} dấu cách`,
  tab: 'Tab',
  blankLines: 'Dòng trống giữa các câu lệnh',
  placeholder: 'Dán SQL vào đây…',
  hint: 'Từ khóa, kiểu dữ liệu và hàm có sẵn của phương ngữ theo kiểu chữ đã chọn; tên bảng, tên cột giữ như cũ.',
  formatting: 'Đang định dạng…',
  errors: {
    unexpectedChar: (found: string, dialect: string) =>
      `${dialect} không đọc được “${found}” ở đây. Phương ngữ đã đúng chưa? Dấu nháy và ký hiệu khác nhau giữa các cơ sở dữ liệu: dấu backtick là của MySQL và BigQuery, [ngoặc vuông] của SQL Server, $1 của PostgreSQL.`,
    unclosedQuote: (quote: string) => `Dấu ${quote} này mở một chuỗi hoặc một tên nhưng không được đóng. Hãy thêm dấu đóng.`,
    unexpectedToken: (found: string, dialect: string) =>
      `“${found}” không hợp lệ ở đây. Hãy kiểm tra dấu ngoặc và dấu phẩy phía trước, và xem ${dialect} có đúng là phương ngữ cần dùng.`,
    unexpectedEnd: 'SQL dừng giữa chừng một câu lệnh: thiếu dấu đóng ngoặc, một END hoặc phần còn lại của biểu thức.',
    invalid: (dialect: string) => `Đây không phải SQL mà ${dialect} đọc được. Hãy kiểm tra dấu ngoặc và xem phương ngữ đã đúng chưa.`,
    failed: (message: string) => `Không định dạng được SQL: ${message}`,
  },
};

export const zh: typeof en = {
  name: 'SQL 格式化',
  description: '按数据库方言格式化 SQL：关键字大小写、缩进、每个子句一行。',
  dialect: '方言',
  standard: '标准 SQL',
  keywords: '关键字',
  upper: '大写',
  lower: '小写',
  preserve: '保持原样',
  indent: '缩进',
  spaces: (n: number) => `${n} 个空格`,
  tab: 'Tab',
  blankLines: '语句之间的空行',
  placeholder: '在这里粘贴 SQL…',
  hint: '关键字、数据类型和方言自带的函数按所选大小写；表名、列名等保持原样。',
  formatting: '正在格式化…',
  errors: {
    unexpectedChar: (found: string, dialect: string) =>
      `${dialect} 在这里不认识“${found}”。方言选对了吗？各数据库的引号和符号不同：反引号属于 MySQL 和 BigQuery，[方括号] 属于 SQL Server，$1 属于 PostgreSQL。`,
    unclosedQuote: (quote: string) => `这个 ${quote} 开始了一个字符串或名称，但没有结束。请补上结束符号。`,
    unexpectedToken: (found: string, dialect: string) => `“${found}”不应出现在这里。请检查它前面的括号和逗号，并确认 ${dialect} 是正确的方言。`,
    unexpectedEnd: 'SQL 在语句中途结束了：缺少右括号、END 或表达式的其余部分。',
    invalid: (dialect: string) => `这不是 ${dialect} 能读懂的 SQL。请检查括号，并确认方言是否正确。`,
    failed: (message: string) => `无法格式化这段 SQL：${message}`,
  },
};
