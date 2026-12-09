#!/usr/bin/env node
// A release's notes (docs/release-notes/v<version>.md) as the Microsoft Store's "What's new in this version": plain
// text of at most 1,500 characters. Bold, code and links lose their marks, list items start with "• ", wrapped lines
// are joined; notes that don't fit keep their first whole lines and end with a link to all of them on GitHub. Used by
// .github/workflows/msix.yml to fill in a submission (DECISIONS D135, RELEASING.md → Microsoft Store).
//
//   node scripts/store-notes.mjs text  <notes.md> <version>                     the text, to look at
//   node scripts/store-notes.mjs apply <notes.md> <version> <in.json> <out.json>  set it in every listing of a
//                                                                                 submission (`msstore submission get`)
//   node scripts/store-notes.mjs check <expected.json> <actual.json>             fail unless both have the same listings
//
// The submission is edited here rather than in PowerShell, whose ConvertFrom-Json turns date-like strings into dates
// and writes them back differently.
import fs from 'node:fs';

/** The Store's limit for "What's new in this version". */
const MAX_CHARS = 1500;

const length = (text) => [...text].length;

/** Inline Markdown as plain text: `**bold**`, `_em_`, `code`, [text](url). */
const plain = (text) =>
  text
    .replace(/\[([^\]]+)\]\([^)]+\)/g, '$1')
    .replace(/\*\*([^*]+)\*\*/g, '$1')
    .replace(/(^|\W)_([^_]+)_(?=\W|$)/g, '$1$2')
    .replace(/`([^`]+)`/g, '$1');

/** The notes as plain-text lines: a paragraph or list item per line, '' between blocks. */
function storeLines(markdown) {
  const lines = [];
  for (const block of markdown.replace(/\r\n/g, '\n').trim().split(/\n\s*\n/)) {
    if (lines.length > 0) lines.push('');
    for (const raw of block.split('\n')) {
      const item = raw.match(/^\s*[-*]\s+(.*)$/);
      if (item) lines.push(`• ${plain(item[1].trim())}`);
      else if (lines.length > 0 && lines.at(-1) !== '') lines[lines.length - 1] += ` ${plain(raw.trim())}`;
      else lines.push(plain(raw.trim()));
    }
  }
  return lines;
}

/** The text for the Store: all of it if it fits, else its first whole lines and a link to the rest. */
function storeNotes(markdown, version) {
  const lines = storeLines(markdown);
  const whole = lines.join('\n');
  if (length(whole) <= MAX_CHARS) return whole;
  const more = `…\nAll the changes: https://github.com/thuong-nm/workdesk/releases/tag/v${version}`;
  const kept = [];
  for (const line of lines) {
    if (length([...kept, line].join('\n')) + 1 + length(more) > MAX_CHARS) break;
    kept.push(line);
  }
  // Don't end on a blank line or on a heading (a line alone in its block) whose content was cut.
  const heading = (i) => i > 0 && lines[i - 1] === '' && lines[i + 1] === '' && !lines[i].startsWith('• ');
  while (kept.length > 0 && (kept.at(-1) === '' || heading(kept.length - 1))) kept.pop();
  return `${kept.join('\n')}\n${more}`;
}

/** A submission as `msstore submission get` printed it. Refuses numbers JSON.parse would round. */
function readSubmission(file) {
  const text = fs.readFileSync(file, 'utf8').replace(/^﻿/, '');
  if (/[:[,]\s*-?\d{16,}/.test(text)) fail(`${file} holds a number too long to keep exactly; fill in What's new in Partner Center.`);
  const submission = JSON.parse(text);
  const listings = submission?.Listings;
  if (!listings || typeof listings !== 'object' || Object.keys(listings).length === 0) fail(`${file} has no Listings.`);
  return submission;
}

/** `value` as JSON with its keys sorted, so two equal objects give the same text. */
const canonical = (value) =>
  JSON.stringify(value, (_key, v) => (v && typeof v === 'object' && !Array.isArray(v) ? Object.fromEntries(Object.entries(v).sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))) : v));

function fail(message) {
  console.error(`store-notes: ${message}`);
  process.exit(1);
}

const [command, ...args] = process.argv.slice(2);
if (command === 'text' && args.length === 2) {
  process.stdout.write(`${storeNotes(fs.readFileSync(args[0], 'utf8'), args[1])}\n`);
} else if (command === 'apply' && args.length === 4) {
  const [notesFile, version, inFile, outFile] = args;
  const notes = storeNotes(fs.readFileSync(notesFile, 'utf8'), version);
  const submission = readSubmission(inFile);
  const locales = Object.keys(submission.Listings);
  for (const locale of locales) {
    const base = submission.Listings[locale]?.BaseListing;
    if (!base || typeof base !== 'object') fail(`the ${locale} listing has no BaseListing.`);
    base.ReleaseNotes = notes;
  }
  fs.writeFileSync(outFile, JSON.stringify(submission), 'utf8');
  console.log(`What's new (${length(notes)} characters) set for: ${locales.join(', ')}.`);
} else if (command === 'check' && args.length === 2) {
  const [expected, actual] = args.map((file) => readSubmission(file).Listings);
  const locales = [...new Set([...Object.keys(expected), ...Object.keys(actual)])];
  const changed = locales.filter((locale) => canonical(expected[locale]) !== canonical(actual[locale]));
  // Names only: the values are the listing's text, and the logs of this public repository are public.
  if (changed.length > 0) fail(`the listings came back different for: ${changed.join(', ')}.`);
  console.log(`The listings came back as sent (${locales.join(', ')}).`);
} else {
  fail('usage: text <notes.md> <version> | apply <notes.md> <version> <in.json> <out.json> | check <expected.json> <actual.json>');
}
