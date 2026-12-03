// Release notes, bundled at build time from docs/release-notes/v<version>.md, so the bell shows them offline.

export interface ReleaseNote {
  /** "0.1.1" */
  version: string;
  /** Markdown. */
  body: string;
}

const files = import.meta.glob<string>('../../../../docs/release-notes/*.md', { query: '?raw', import: 'default', eager: true });

/** "1.2.10" vs "1.2.9", by number; a pre-release ("0.2.0-beta.1") comes before its release. */
export function compareVersions(a: string, b: string): number {
  const split = (v: string) => {
    const [core, pre = ''] = v.trim().replace(/^v/, '').split('-', 2);
    return { nums: core.split('.').map((n) => Number.parseInt(n, 10) || 0), pre };
  };
  const x = split(a);
  const y = split(b);
  for (let i = 0; i < Math.max(x.nums.length, y.nums.length); i++) {
    const d = (x.nums[i] ?? 0) - (y.nums[i] ?? 0);
    if (d !== 0) return Math.sign(d);
  }
  if (x.pre === y.pre) return 0;
  if (!x.pre || !y.pre) return x.pre ? -1 : 1;
  return x.pre < y.pre ? -1 : 1;
}

/** Every bundled note, newest version first. */
export const RELEASE_NOTES: ReleaseNote[] = Object.entries(files)
  .flatMap(([path, body]) => {
    const m = /\/v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)\.md$/.exec(path);
    return m ? [{ version: m[1], body: body.trim() }] : [];
  })
  .sort((a, b) => compareVersions(b.version, a.version));
