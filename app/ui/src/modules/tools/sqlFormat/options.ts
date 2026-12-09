// The SQL Formatter's options, results and errors, apart from sql-formatter itself: the view needs these at once, the
// library only where it formats (the worker, or the UI thread when there are no workers).

/** The dialects sql-formatter knows, most used first. Their names are products' names, the same in every language. */
export const DIALECTS = [
  ['sql', ''],
  ['postgresql', 'PostgreSQL'],
  ['mysql', 'MySQL'],
  ['mariadb', 'MariaDB'],
  ['sqlite', 'SQLite'],
  ['transactsql', 'SQL Server (T-SQL)'],
  ['plsql', 'Oracle PL/SQL'],
  ['bigquery', 'BigQuery'],
  ['clickhouse', 'ClickHouse'],
  ['db2', 'IBM Db2'],
  ['db2i', 'IBM Db2 for i'],
  ['duckdb', 'DuckDB'],
  ['hive', 'Apache Hive'],
  ['n1ql', 'Couchbase N1QL'],
  ['redshift', 'Amazon Redshift'],
  ['singlestoredb', 'SingleStoreDB'],
  ['snowflake', 'Snowflake'],
  ['spark', 'Spark SQL'],
  ['tidb', 'TiDB'],
  ['trino', 'Trino / Presto'],
] as const;

export type Dialect = (typeof DIALECTS)[number][0];
export const DIALECT_IDS: readonly Dialect[] = DIALECTS.map(([id]) => id);

export type KeywordCase = 'upper' | 'lower' | 'preserve';
export type Indent = '2' | '4' | 'tab';

export interface SqlOptions {
  dialect: Dialect;
  /** Keywords, data types and the dialect's own functions (SELECT, VARCHAR, COUNT); names stay as written. */
  keywordCase: KeywordCase;
  indent: Indent;
  /** Empty lines between two statements. */
  blankLines: number;
}

/** Why the SQL can't be formatted; the view words it (S.tool.sqlFormat.errors). Lines and columns are 1-based. */
export type SqlError =
  | { code: 'unexpectedChar'; line: number; column: number; found: string }
  | { code: 'unclosedQuote'; line: number; column: number; quote: string }
  | { code: 'unexpectedToken'; line: number; column: number; found: string }
  | { code: 'unexpectedEnd'; line: number; column: number }
  | { code: 'invalid' }
  /** A message sql-formatter gave that isn't one of the above: its first line. */
  | { code: 'failed'; message: string };

export type FormatResult = { ok: true; text: string } | { ok: false; error: SqlError };

/** SQL to format, and how: what the view sends the worker (sql.worker.ts). */
export interface SqlInput {
  text: string;
  options: SqlOptions;
}
