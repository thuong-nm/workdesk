// Every tool's text, gathered from `<id>/strings.ts` into `S.tool` (lib/strings.ts and its translations). A tool's id
// is its key here, so the registry can't name a tool without text, and a translation can't miss one.
import * as date from './date/strings';
import * as cron from './cron/strings';
import * as numberBase from './numberBase/strings';
import * as jsonTable from './jsonTable/strings';
import * as jsonYaml from './jsonYaml/strings';
import * as escape from './escape/strings';
import * as listCompare from './listCompare/strings';
import * as markdown from './markdown/strings';
import * as textAnalyzer from './textAnalyzer/strings';
import * as textDiff from './textDiff/strings';
import * as base64Image from './base64Image/strings';
import * as base64Text from './base64Text/strings';
import * as certificate from './certificate/strings';
import * as gzip from './gzip/strings';
import * as html from './html/strings';
import * as jwt from './jwt/strings';
import * as qrCode from './qrCode/strings';
import * as url from './url/strings';
import * as jsonFormat from './jsonFormat/strings';
import * as sqlFormat from './sqlFormat/strings';
import * as xmlFormat from './xmlFormat/strings';
import * as lorem from './lorem/strings';
import * as password from './password/strings';
import * as uuid from './uuid/strings';
import * as hash from './hash/strings';
import * as colorBlind from './colorBlind/strings';
import * as imageConvert from './imageConvert/strings';
import * as jsonPath from './jsonPath/strings';
import * as regex from './regex/strings';
import * as xmlXsd from './xmlXsd/strings';

export const toolEn = {
  date: date.en,
  cron: cron.en,
  numberBase: numberBase.en,
  jsonTable: jsonTable.en,
  jsonYaml: jsonYaml.en,
  escape: escape.en,
  listCompare: listCompare.en,
  markdown: markdown.en,
  textAnalyzer: textAnalyzer.en,
  textDiff: textDiff.en,
  base64Image: base64Image.en,
  base64Text: base64Text.en,
  certificate: certificate.en,
  gzip: gzip.en,
  html: html.en,
  jwt: jwt.en,
  qrCode: qrCode.en,
  url: url.en,
  jsonFormat: jsonFormat.en,
  sqlFormat: sqlFormat.en,
  xmlFormat: xmlFormat.en,
  lorem: lorem.en,
  password: password.en,
  uuid: uuid.en,
  hash: hash.en,
  colorBlind: colorBlind.en,
  imageConvert: imageConvert.en,
  jsonPath: jsonPath.en,
  regex: regex.en,
  xmlXsd: xmlXsd.en,
};

export const toolVi: typeof toolEn = {
  date: date.vi,
  cron: cron.vi,
  numberBase: numberBase.vi,
  jsonTable: jsonTable.vi,
  jsonYaml: jsonYaml.vi,
  escape: escape.vi,
  listCompare: listCompare.vi,
  markdown: markdown.vi,
  textAnalyzer: textAnalyzer.vi,
  textDiff: textDiff.vi,
  base64Image: base64Image.vi,
  base64Text: base64Text.vi,
  certificate: certificate.vi,
  gzip: gzip.vi,
  html: html.vi,
  jwt: jwt.vi,
  qrCode: qrCode.vi,
  url: url.vi,
  jsonFormat: jsonFormat.vi,
  sqlFormat: sqlFormat.vi,
  xmlFormat: xmlFormat.vi,
  lorem: lorem.vi,
  password: password.vi,
  uuid: uuid.vi,
  hash: hash.vi,
  colorBlind: colorBlind.vi,
  imageConvert: imageConvert.vi,
  jsonPath: jsonPath.vi,
  regex: regex.vi,
  xmlXsd: xmlXsd.vi,
};

export const toolZh: typeof toolEn = {
  date: date.zh,
  cron: cron.zh,
  numberBase: numberBase.zh,
  jsonTable: jsonTable.zh,
  jsonYaml: jsonYaml.zh,
  escape: escape.zh,
  listCompare: listCompare.zh,
  markdown: markdown.zh,
  textAnalyzer: textAnalyzer.zh,
  textDiff: textDiff.zh,
  base64Image: base64Image.zh,
  base64Text: base64Text.zh,
  certificate: certificate.zh,
  gzip: gzip.zh,
  html: html.zh,
  jwt: jwt.zh,
  qrCode: qrCode.zh,
  url: url.zh,
  jsonFormat: jsonFormat.zh,
  sqlFormat: sqlFormat.zh,
  xmlFormat: xmlFormat.zh,
  lorem: lorem.zh,
  password: password.zh,
  uuid: uuid.zh,
  hash: hash.zh,
  colorBlind: colorBlind.zh,
  imageConvert: imageConvert.zh,
  jsonPath: jsonPath.zh,
  regex: regex.zh,
  xmlXsd: xmlXsd.zh,
};

export type ToolId = keyof typeof toolEn;
