import { useDeferredValue, useEffect, useId, useMemo, useState } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { cn } from '@/lib/cn';
import { FieldRow, TextInput } from '@/components/ui/Field';
import { Icon } from '@/components/sketch/Icon';
import { Panes, Toggle } from '../components/Options';
import { TextPane } from '../components/TextPane';
import { position } from '../lib/text';
import { useToolState } from '../store';
import { algInfo, claimRows, parseJwt, relativeUnit, verifyJwt, type ClaimRow, type DecodedJwt, type JwtError, type VerifyKey, type VerifyResult } from './logic';

// The secret and the key are never persisted (only in memory while the app runs, like every input).
const DEFAULTS = { input: '', secret: '', secretBase64: false, publicKey: '' };
const PERSIST = ['secretBase64'] as const;

/** An HS256 token signed with SAMPLE_SECRET; the example fills in both, so the check shows at once. */
const SAMPLE =
  'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJpc3MiOiJodHRwczovL2F1dGguZXhhbXBsZS5jb20iLCJzdWIiOiJ1c2VyLTQyIiwiYXVkIjoid29ya2Rlc2siLCJuYW1lIjoiTmd1eeG7hW4gVsSDbiBBbiIsImlhdCI6MTc2NTE1MjAwMCwibmJmIjoxNzY1MTUyMDAwLCJleHAiOjE4OTM0NTYwMDB9.DSVYit-j-JRvM9L57-EnQsVFmwTj6zGA0gp8Qp24GqA';
const SAMPLE_SECRET = 'workdesk-secret';

function parseErrorText(input: string, e: JwtError): string {
  const t = S.tool.jwt;
  switch (e.code) {
    case 'parts':
      return t.errors.parts(e.count);
    case 'encrypted':
      return t.errors.encrypted;
    case 'badChar': {
      const { line, column } = position(input, e.index);
      return S.tools.errorAt(line, column, t.errors.badChar(t.parts[e.part], e.found));
    }
    case 'badLength':
      return t.errors.badLength(t.parts[e.part]);
    case 'notText':
      return t.errors.notText(t.parts[e.part]);
    case 'headerNotJson':
      return t.errors.headerNotJson;
  }
}

/** The clock, read again every `everyMs`, so "expires in 2 minutes" stays true while the tool is open. */
function useNow(everyMs: number): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), everyMs);
    return () => clearInterval(id);
  }, [everyMs]);
  return now;
}

/** A claim's value as shown, and what it means now (with the colour that says whether it is a problem). */
function describeClaim(row: ClaimRow, now: number): { value: string; note: string; tone: string } {
  const t = S.tool.jwt;
  if (!('seconds' in row)) return { value: row.text, note: '', tone: '' };
  const ms = row.seconds === null ? NaN : row.seconds * 1000;
  if (!Number.isFinite(new Date(ms).getTime())) return { value: row.raw, note: t.notSeconds, tone: 'text-danger' };
  const value = new Intl.DateTimeFormat(dateLocale(), { dateStyle: 'medium', timeStyle: 'long' }).format(ms);
  const rel = new Intl.RelativeTimeFormat(dateLocale(), { numeric: 'always' }).format(...relativeUnit(ms - now));
  if (row.name === 'exp') return ms <= now ? { value, note: t.expired(rel), tone: 'text-danger' } : { value, note: t.expires(rel), tone: 'text-ink' };
  if (row.name === 'nbf') return ms > now ? { value, note: t.notYet(rel), tone: 'text-danger' } : { value, note: t.active(rel), tone: 'text-ink-muted' };
  // A minute of difference between two clocks is not worth a warning.
  return ms > now + 60_000 ? { value, note: t.issuedFuture(rel), tone: 'text-danger' } : { value, note: t.issued(rel), tone: 'text-ink-muted' };
}

/** iss, sub, aud, then the dates (in the UI's language, with how long ago or how soon). */
function Claims({ rows }: { rows: ClaimRow[] }) {
  const t = S.tool.jwt;
  const id = useId();
  const now = useNow(15_000);
  return (
    <section aria-labelledby={id} className="flex flex-col">
      <h3 id={id} className="field-label">
        {t.claims}
      </h3>
      <table className="w-full">
        <tbody>
          {rows.map((row) => {
            const { value, note, tone } = describeClaim(row, now);
            return (
              <tr key={row.name} className="border-b-thin border-ink-faint">
                <th scope="row" className="w-48 py-1 pr-4 text-left align-top font-normal">
                  <span className="wd-text-label text-ink-muted">{t.claimNames[row.name]}</span>{' '}
                  <code className="wd-text-code text-ink-muted">{row.name}</code>
                </th>
                <td className="wd-text-body break-all py-1 pr-4 align-top text-ink">{value}</td>
                <td className={cn('wd-text-body py-1 align-top', tone)}>{note}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </section>
  );
}

function verdictText(result: VerifyResult, alg: string, hmac: boolean): { text: string; tone: string; icon?: 'check' | 'close' } {
  const t = S.tool.jwt;
  switch (result.status) {
    case 'valid':
      return { text: t.result.valid, tone: 'text-pen-green', icon: 'check' };
    case 'invalid':
      return { text: t.result.invalid, tone: 'text-danger', icon: 'close' };
    case 'unsigned':
      return { text: t.result.unsigned, tone: 'text-danger', icon: 'close' };
    case 'needKey':
      return { text: hmac ? t.result.needSecret : t.result.needKey, tone: 'text-ink-muted' };
    case 'error': {
      const e = t.errors;
      const text =
        result.code === 'badSignatureLength'
          ? e.badSignatureLength(alg, result.expected, result.actual)
          : {
              noAlg: e.noAlg,
              unsupportedAlg: e.unsupportedAlg(alg),
              noSignature: e.noSignature,
              badSecretBase64: e.badSecretBase64,
              certificate: e.certificate,
              pkcs1: e.pkcs1,
              privateKey: e.privateKey,
              notPem: e.notPem,
              badPem: e.badPem,
              noJwkMatch: e.noJwkMatch,
              keyMismatch: e.keyMismatch(alg),
              noCrypto: e.noCrypto,
              failed: e.failed,
            }[result.code];
      return { text, tone: 'text-danger' };
    }
  }
}

/** The signature check: the secret or the public key the header's alg needs, and the verdict. */
function Signature({ jwt }: { jwt: DecodedJwt }) {
  const t = S.tool.jwt;
  const [state, patch] = useToolState('jwt', DEFAULTS, PERSIST);
  const id = useId();
  const alg = typeof jwt.header.alg === 'string' ? jwt.header.alg : '';
  const family = algInfo(alg)?.family;
  const key: VerifyKey = useMemo(
    () => ({ secret: state.secret, secretBase64: state.secretBase64, publicKey: state.publicKey }),
    [state.secret, state.secretBase64, state.publicKey],
  );
  // WebCrypto answers later: a verdict counts only for the token and key it was asked about.
  const [verdict, setVerdict] = useState<{ jwt: DecodedJwt; key: VerifyKey; result: VerifyResult } | null>(null);
  useEffect(() => {
    let stale = false;
    void verifyJwt(jwt, key)
      .catch((): VerifyResult => ({ status: 'error', code: 'failed' }))
      .then((result) => {
        if (!stale) setVerdict({ jwt, key, result });
      });
    return () => {
      stale = true;
    };
  }, [jwt, key]);
  const result = verdict && verdict.jwt === jwt && verdict.key === key ? verdictText(verdict.result, alg, family === 'hmac') : null;

  return (
    <section aria-labelledby={id} className="flex flex-col gap-3">
      <div className="flex items-baseline gap-2">
        <h3 id={id} className="field-label mb-0">
          {t.signature}
        </h3>
        {alg && <span className="wd-text-pencil-note text-ink-muted">{t.alg(alg)}</span>}
      </div>
      {family === 'hmac' && (
        <div className="flex flex-wrap items-end gap-x-6 gap-y-2">
          <FieldRow label={t.secret} htmlFor={`${id}-secret`} className="min-w-0 max-w-prose flex-1">
            <TextInput
              id={`${id}-secret`}
              value={state.secret}
              onChange={(e) => patch({ secret: e.target.value })}
              placeholder={t.secretPlaceholder}
              autoComplete="off"
              spellCheck={false}
            />
          </FieldRow>
          <Toggle label={t.secretBase64} checked={state.secretBase64} onChange={(secretBase64) => patch({ secretBase64 })} />
        </div>
      )}
      {family && family !== 'hmac' && (
        <TextPane
          label={t.publicKey}
          value={state.publicKey}
          onChange={(publicKey) => patch({ publicKey })}
          placeholder={t.publicKeyPlaceholder}
          rows={7}
          wrap={false}
          hint={t.keyHint}
        />
      )}
      <p role="status" className={cn('wd-text-body-strong flex min-h-6 items-start gap-2', result?.tone)}>
        {result?.icon && <Icon name={result.icon} className="mt-half size-4 shrink-0" />}
        {result?.text}
      </p>
    </section>
  );
}

/** JWT: the header and payload decoded, the registered claims read, and the signature checked with WebCrypto. */
export default function JwtTool() {
  const t = S.tool.jwt;
  const [state, patch] = useToolState('jwt', DEFAULTS, PERSIST);
  const input = useDeferredValue(state.input);
  const parsed = useMemo(() => parseJwt(input), [input]);
  const jwt = parsed?.ok ? parsed.jwt : null;
  const claims = useMemo(() => (jwt ? claimRows(jwt.payload) : []), [jwt]);

  return (
    <div className="flex flex-col gap-4">
      <TextPane
        label={t.token}
        value={state.input}
        onChange={(text) =>
          // The example comes with its secret, so its signature check shows at once.
          patch(text === SAMPLE && !state.secret ? { input: text, secret: SAMPLE_SECRET, secretBase64: false } : { input: text })
        }
        placeholder={t.placeholder}
        sample={SAMPLE}
        rows={5}
        error={parsed && !parsed.ok ? parseErrorText(input, parsed.error) : undefined}
        hint={t.tokenHint}
      />
      {jwt && (
        <>
          <Panes>
            <TextPane label={t.header} value={jwt.headerText} rows={10} />
            <TextPane label={t.payload} value={jwt.payloadText} rows={10} hint={jwt.payloadIsJson ? undefined : t.payloadNotJson} />
          </Panes>
          {claims.length > 0 && <Claims rows={claims} />}
          <Signature jwt={jwt} />
        </>
      )}
    </div>
  );
}
