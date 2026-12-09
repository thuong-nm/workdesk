// The tools, in the order the list shows them. A tool is a folder `<id>/` with `View.tsx` (its default export is the
// tool), `strings.ts` (en / vi / zh, gathered in ./strings.ts) and usually `logic.ts` (pure functions, tested). Its
// view is loaded the first time it is opened, with whatever library it needs, so the app starts no slower.
import type { ComponentType } from 'react';
import type { ToolId } from './strings';

export type { ToolId } from './strings';

export type ToolGroup = 'converters' | 'text' | 'encoders' | 'formatters' | 'generators' | 'graphic' | 'testers';
export const GROUPS: readonly ToolGroup[] = ['converters', 'text', 'encoders', 'formatters', 'generators', 'graphic', 'testers'];

export interface ToolDef {
  id: ToolId;
  group: ToolGroup;
  /** Words the search finds it by besides its name and description, in no particular language ("md5 sha checksum"). */
  keywords: string;
  load: () => Promise<{ default: ComponentType }>;
}

export const TOOLS: readonly ToolDef[] = [
  // Converters
  { id: 'cron', group: 'converters', keywords: 'cron crontab schedule job quartz next run', load: () => import('./cron/View') },
  { id: 'date', group: 'converters', keywords: 'timestamp unix epoch iso 8601 time zone utc', load: () => import('./date/View') },
  { id: 'jsonTable', group: 'converters', keywords: 'json array table csv tsv excel sheets spreadsheet', load: () => import('./jsonTable/View') },
  { id: 'jsonYaml', group: 'converters', keywords: 'json yaml yml convert', load: () => import('./jsonYaml/View') },
  { id: 'numberBase', group: 'converters', keywords: 'binary octal decimal hex hexadecimal radix', load: () => import('./numberBase/View') },
  // Text
  { id: 'escape', group: 'text', keywords: 'escape unescape string quote backslash json javascript csv sql xml regex unicode', load: () => import('./escape/View') },
  { id: 'listCompare', group: 'text', keywords: 'list compare diff intersection union difference lines', load: () => import('./listCompare/View') },
  { id: 'markdown', group: 'text', keywords: 'markdown md preview render html gfm', load: () => import('./markdown/View') },
  { id: 'textAnalyzer', group: 'text', keywords: 'count words characters lines case camel snake kebab sort dedupe slug accents', load: () => import('./textAnalyzer/View') },
  { id: 'textDiff', group: 'text', keywords: 'diff compare text difference changes', load: () => import('./textDiff/View') },
  // Encoders / decoders
  { id: 'base64Image', group: 'encoders', keywords: 'base64 image picture photo data uri url png jpeg svg embed', load: () => import('./base64Image/View') },
  { id: 'base64Text', group: 'encoders', keywords: 'base64 encode decode atob btoa', load: () => import('./base64Text/View') },
  { id: 'certificate', group: 'encoders', keywords: 'certificate cert x509 x.509 pem der crt cer ssl tls https chain fingerprint expiry', load: () => import('./certificate/View') },
  { id: 'gzip', group: 'encoders', keywords: 'gzip gz compress decompress deflate zip', load: () => import('./gzip/View') },
  { id: 'html', group: 'encoders', keywords: 'html entities entity encode decode escape', load: () => import('./html/View') },
  { id: 'jwt', group: 'encoders', keywords: 'jwt json web token decode verify signature bearer', load: () => import('./jwt/View') },
  { id: 'qrCode', group: 'encoders', keywords: 'qr code qrcode barcode scan read generate', load: () => import('./qrCode/View') },
  { id: 'url', group: 'encoders', keywords: 'url uri percent encode decode query string parse', load: () => import('./url/View') },
  // Formatters
  { id: 'jsonFormat', group: 'formatters', keywords: 'json format pretty print beautify minify validate', load: () => import('./jsonFormat/View') },
  { id: 'sqlFormat', group: 'formatters', keywords: 'sql format pretty print beautify query postgres mysql', load: () => import('./sqlFormat/View') },
  { id: 'xmlFormat', group: 'formatters', keywords: 'xml format pretty print beautify minify', load: () => import('./xmlFormat/View') },
  // Generators
  { id: 'hash', group: 'generators', keywords: 'hash checksum md5 sha1 sha256 sha512 sha3 crc32 hmac digest', load: () => import('./hash/View') },
  { id: 'lorem', group: 'generators', keywords: 'lorem ipsum placeholder dummy text', load: () => import('./lorem/View') },
  { id: 'password', group: 'generators', keywords: 'password random secret generator strong', load: () => import('./password/View') },
  { id: 'uuid', group: 'generators', keywords: 'uuid guid v4 v7 random id', load: () => import('./uuid/View') },
  // Graphic
  { id: 'colorBlind', group: 'graphic', keywords: 'color colour blind blindness vision deficiency protanopia deuteranopia tritanopia achromatopsia accessibility', load: () => import('./colorBlind/View') },
  { id: 'imageConvert', group: 'graphic', keywords: 'image picture photo convert png jpeg jpg webp resize shrink batch', load: () => import('./imageConvert/View') },
  // Testers
  { id: 'jsonPath', group: 'testers', keywords: 'jsonpath json path query filter', load: () => import('./jsonPath/View') },
  { id: 'regex', group: 'testers', keywords: 'regex regexp regular expression match replace test', load: () => import('./regex/View') },
  { id: 'xmlXsd', group: 'testers', keywords: 'xml xsd schema validate validation valid well-formed libxml2 xmllint', load: () => import('./xmlXsd/View') },
];

/** What the module opens the first time. */
export const DEFAULT_TOOL: ToolId = 'jsonFormat';

export const isToolId = (id: string): id is ToolId => TOOLS.some((t) => t.id === id);
export const findTool = (id: ToolId): ToolDef => TOOLS.find((t) => t.id === id) ?? TOOLS[0];
