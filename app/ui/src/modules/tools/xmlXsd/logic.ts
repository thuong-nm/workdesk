// The XML / XSD tool: libxml2's xmllint, compiled to WebAssembly (xmllint-wasm, D134), checks that the XML is
// well-formed and, given a schema, valid against it. This file turns what the tool holds into xmllint's input files
// and xmllint's report (its stderr, one line per problem) into problems the view can show. It runs in the tool's
// worker (xsd.worker.ts) and in tests, with the Node build of the same library.

/** A file xmllint can read besides the XML and the schema: one the schema includes or imports, by the name it uses. */
export interface SchemaFile {
  name: string;
  contents: string;
}

export interface XsdInput {
  xml: string;
  /** The schema the XML must follow; blank: the XML is only checked to be well-formed. */
  schema: string;
  /** Files the schema includes or imports (`schemaLocation="types.xsd"`), under those names. */
  others: SchemaFile[];
}

/** The names the XML and the schema have for xmllint (and in its messages). */
export const XML_NAME = 'document.xml';
export const SCHEMA_NAME = 'schema.xsd';
/** More than this many bytes, XML, schema and other files together, is refused: xmllint would run out of memory. */
export const MAX_BYTES = 20 * 1024 * 1024;

/** Which file a problem is in: the XML, the schema, one of the other files (by name), or none that is known. */
export type Where = { file: 'xml' } | { file: 'schema' } | { file: 'other'; name: string } | { file: null };

export interface Problem {
  where: Where;
  /** 1-based; `null` when xmllint gives none. */
  line: number | null;
  /** What xmllint calls it: "parser error", "Schemas validity error", "namespace error", "warning"… */
  kind: string;
  message: string;
  /** For a parse error, the text around it and a caret under the place, as xmllint prints them. */
  context: { text: string; caret: string } | null;
}

export type XsdResult =
  /** Valid against the schema, or well-formed when there was none; `notes`: warnings xmllint gave anyway. */
  | { kind: 'valid'; schema: boolean; notes: Problem[] }
  /** The XML isn't well-formed XML. */
  | { kind: 'notWellFormed'; problems: Problem[] }
  /** Well-formed, but it breaks the schema. */
  | { kind: 'invalid'; problems: Problem[] }
  /** The schema could not be read or compiled; `missing`: files it includes or imports that weren't given. */
  | { kind: 'badSchema'; problems: Problem[]; missing: string[] }
  /** Too big to check (`limit` bytes). */
  | { kind: 'tooBig'; limit: number }
  /** A name xmllint would take for one of its options (it starts with "-"). */
  | { kind: 'badName'; name: string }
  /** xmllint ran out of memory (the input is too deep or too large for it). */
  | { kind: 'outOfMemory' }
  /** xmllint stopped without a verdict, saying `message`. */
  | { kind: 'failed'; message: string };

/** What xmllint-wasm's `validateXML` takes and gives, as far as this tool uses it (the browser and Node builds alike). */
export interface XmllintFile {
  fileName: string;
  contents: string;
}
export interface XmllintOptions {
  xml: XmllintFile[];
  schema?: XmllintFile[];
  preload?: XmllintFile[];
  initialMemoryPages?: number;
  maxMemoryPages?: number;
}
export type ValidateXml = (options: XmllintOptions) => Promise<{ valid: boolean; rawOutput: string }>;

/** 64 KiB pages: xmllint starts with 16 MiB and may grow to 512 MiB, enough for the largest input taken. */
const INITIAL_PAGES = 256;
const MAX_PAGES = 8192;

const byteLength = (text: string) => new TextEncoder().encode(text).length;

/** xmllint-wasm refuses a file name that its command line would read as an option. */
const looksLikeOption = (name: string) => /(^|\s)-/.test(name);

/** Checks `input` with `validateXML` (the browser build in the worker, the Node build in tests). Never throws. */
export async function validateWith(validateXML: ValidateXml, input: XsdInput): Promise<XsdResult> {
  const total = byteLength(input.xml) + byteLength(input.schema) + input.others.reduce((n, f) => n + byteLength(f.contents), 0);
  if (total > MAX_BYTES) return { kind: 'tooBig', limit: MAX_BYTES };
  const badName = input.others.find((f) => looksLikeOption(f.name));
  if (badName) return { kind: 'badName', name: badName.name };
  const withSchema = input.schema.trim() !== '';
  try {
    const result = await validateXML({
      xml: [{ fileName: XML_NAME, contents: input.xml }],
      schema: withSchema ? [{ fileName: SCHEMA_NAME, contents: input.schema }] : [],
      // Written next to the schema, where its include / import finds them.
      preload: withSchema ? input.others.map((f) => ({ fileName: f.name, contents: f.contents })) : [],
      initialMemoryPages: INITIAL_PAGES,
      maxMemoryPages: MAX_PAGES,
    });
    return readReport(result.rawOutput, result.valid, withSchema, input.others);
  } catch (e) {
    // xmllint ended with an exit code that isn't a verdict (5: the schema didn't compile): the error holds its report
    // and the code. Anything else is the library's worker failing.
    const message = e instanceof Error ? e.message : '';
    if (message.startsWith('WASM Abort')) return { kind: 'outOfMemory' };
    if (typeof (e as { code?: unknown } | null)?.code !== 'number') return { kind: 'failed', message: message || String(e) };
    return readReport(message, false, withSchema, input.others);
  }
}

// `document.xml:3: element price: Schemas validity error : Element 'price': 'abc' is not a valid value…`
const PROBLEM = /^(.+?):(\d+): (?:element [^:]+: )?(.+?) : (.*)$/;
// `Schemas parser error : Failed to parse the XML resource 'schema.xsd'.`, `warning: failed to load external entity…`
const LOOSE = /^([A-Za-z][A-Za-z ]*?) ?: (.*)$/;
const SUMMARY = [/^.+ validates$/, /^.+ fails to validate$/, /^WXS schema .+ failed to compile$/];
const MISSING = [/Failed to load the document '([^']+)' for (?:inclusion|import|redefinition)/, /failed to load external entity "([^"]+)"/];

/**
 * xmllint's report as problems, and the verdict. `valid` is what xmllint-wasm made of the exit code; a report holding
 * a parse error in the XML means it isn't well-formed, one from compiling the schema means the schema is at fault.
 */
export function readReport(report: string, valid: boolean, withSchema: boolean, others: readonly SchemaFile[]): XsdResult {
  const where = (name: string): Where => {
    if (name === XML_NAME) return { file: 'xml' };
    if (name === SCHEMA_NAME) return { file: 'schema' };
    return others.some((f) => f.name === name) ? { file: 'other', name } : { file: null };
  };
  const problems: Problem[] = [];
  const missing = new Set<string>();
  let compileFailed = false;
  const lines = report.split('\n');
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (line.trim() === '') continue;
    if (/^WXS schema .+ failed to compile$/.test(line)) compileFailed = true;
    if (SUMMARY.some((re) => re.test(line))) continue;
    for (const re of MISSING) {
      const m = re.exec(line);
      if (m) missing.add(m[1]);
    }
    const m = PROBLEM.exec(line);
    if (m) {
      const problem: Problem = { where: where(m[1]), line: Number(m[2]), kind: m[3], message: m[4], context: null };
      // A parse error is followed by the text around it and a line with a caret under the place.
      const caret = lines[i + 2];
      if (/error|warning/.test(m[3]) && lines[i + 1] !== undefined && caret !== undefined && /^ *\^$/.test(caret)) {
        problem.context = { text: lines[i + 1], caret };
        i += 2;
      }
      problems.push(problem);
      continue;
    }
    const loose = LOOSE.exec(line);
    problems.push({ where: { file: null }, line: null, kind: loose ? loose[1] : '', message: loose ? loose[2] : line, context: null });
  }
  if (valid) return { kind: 'valid', schema: withSchema, notes: problems };
  const inXml = (p: Problem) => p.where.file === 'xml';
  if (problems.some((p) => inXml(p) && /parser error|namespace error/.test(p.kind))) return { kind: 'notWellFormed', problems };
  if (compileFailed || problems.some((p) => !inXml(p) && /error/.test(p.kind))) {
    // Leave out what a missing file was already named for.
    return { kind: 'badSchema', problems: problems.filter((p) => !(p.kind === 'warning' && MISSING[1].test(`${p.kind}: ${p.message}`))), missing: [...missing] };
  }
  if (problems.length > 0) return { kind: 'invalid', problems };
  return { kind: 'failed', message: report.trim() };
}

/** The names a schema includes or imports (`schemaLocation`), in order, each once: the files it needs beside it. */
export function schemaLocations(schema: string): string[] {
  const names: string[] = [];
  for (const m of schema.matchAll(/<(?:[\w.-]+:)?(?:include|import|redefine|override)\b[^>]*?\bschemaLocation\s*=\s*(["'])(.*?)\1/g)) {
    if (!names.includes(m[2])) names.push(m[2]);
  }
  return names;
}
