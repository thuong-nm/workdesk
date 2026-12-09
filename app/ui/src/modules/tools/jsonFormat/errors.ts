// The JSON parser's errors in words (S.tool.jsonFormat.errors): the JSON tools that read JSON share them.
import { S } from '@/lib/strings';
import { MAX_DEPTH, type JsonError } from './logic';

/** The error in words, where it is. */
export function jsonErrorText(e: JsonError): string {
  const t = S.tool.jsonFormat.errors;
  const found = e.found ?? '';
  const message = {
    empty: t.empty,
    unexpectedEnd: t.unexpectedEnd,
    unexpectedChar: t.unexpectedChar(found),
    expectedValue: t.expectedValue(found),
    expectedKey: t.expectedKey(found),
    singleQuotes: t.singleQuotes,
    expectedColon: t.expectedColon(found),
    expectedCommaOrEnd: t.expectedCommaOrEnd(found, e.closer ?? '}'),
    trailingComma: t.trailingComma,
    comment: t.comment,
    badString: t.badString,
    badEscape: t.badEscape,
    badNumber: t.badNumber,
    trailingText: t.trailingText(found),
    tooDeep: t.tooDeep(MAX_DEPTH),
  }[e.code];
  return S.tools.errorAt(e.line, e.column, message);
}
