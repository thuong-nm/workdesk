// Every tool's text, gathered from `<id>/strings.ts` into `S.tool` (lib/strings.ts and its translations). A tool's id
// is its key here, so the registry can't name a tool without text, and a translation can't miss one.
import * as date from './date/strings';
import * as numberBase from './numberBase/strings';
import * as jsonTable from './jsonTable/strings';
import * as escape from './escape/strings';
import * as listCompare from './listCompare/strings';
import * as textAnalyzer from './textAnalyzer/strings';
import * as base64Text from './base64Text/strings';
import * as html from './html/strings';
import * as jwt from './jwt/strings';
import * as url from './url/strings';
import * as jsonFormat from './jsonFormat/strings';
import * as lorem from './lorem/strings';
import * as password from './password/strings';
import * as uuid from './uuid/strings';
import * as regex from './regex/strings';

export const toolEn = {
  date: date.en,
  numberBase: numberBase.en,
  jsonTable: jsonTable.en,
  escape: escape.en,
  listCompare: listCompare.en,
  textAnalyzer: textAnalyzer.en,
  base64Text: base64Text.en,
  html: html.en,
  jwt: jwt.en,
  url: url.en,
  jsonFormat: jsonFormat.en,
  lorem: lorem.en,
  password: password.en,
  uuid: uuid.en,
  regex: regex.en,
};

export const toolVi: typeof toolEn = {
  date: date.vi,
  numberBase: numberBase.vi,
  jsonTable: jsonTable.vi,
  escape: escape.vi,
  listCompare: listCompare.vi,
  textAnalyzer: textAnalyzer.vi,
  base64Text: base64Text.vi,
  html: html.vi,
  jwt: jwt.vi,
  url: url.vi,
  jsonFormat: jsonFormat.vi,
  lorem: lorem.vi,
  password: password.vi,
  uuid: uuid.vi,
  regex: regex.vi,
};

export const toolZh: typeof toolEn = {
  date: date.zh,
  numberBase: numberBase.zh,
  jsonTable: jsonTable.zh,
  escape: escape.zh,
  listCompare: listCompare.zh,
  textAnalyzer: textAnalyzer.zh,
  base64Text: base64Text.zh,
  html: html.zh,
  jwt: jwt.zh,
  url: url.zh,
  jsonFormat: jsonFormat.zh,
  lorem: lorem.zh,
  password: password.zh,
  uuid: uuid.zh,
  regex: regex.zh,
};

export type ToolId = keyof typeof toolEn;
