import { useDeferredValue, useEffect, useMemo, useState, type ReactNode } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { cn } from '@/lib/cn';
import { toast } from '@/stores/toasts';
import { Button } from '@/components/ui/Button';
import { DropZone, FileInfo, OpenFileButton, type FileKinds } from '../components/FilePick';
import { CopyButton, CopyIconButton, PaneButton, TextPane } from '../components/TextPane';
import { readFileBytes } from '../lib/files';
import { formatBytes, position } from '../lib/text';
import { useToolState } from '../store';
import type { DerProblem } from './asn1';
import { fileText, isPfxName, issuers, looksLikeDer, MAX_FILE_BYTES, readFile, readText, relativeUnit, toPem, validity, visible, type Entry, type EntryError, type ValidityStatus } from './logic';
import { SAMPLE } from './sample';
import { isWeakSignature, nameAttribute, UPN, type Certificate, type Extension, type ExtensionValue, type GeneralName, type Name, type PublicKey } from './x509';

/** A file opened as bytes (DER, or one refused by its name); a text file goes into the text box instead. */
interface OpenedFile {
  name: string;
  size: number;
  bytes: Uint8Array;
}

// What is pasted or opened stays in memory only, like every tool input.
const DEFAULTS = { input: '', file: null as OpenedFile | null };

const ACCEPT = '.pem,.crt,.cer,.der,.cert,.ca-bundle,.txt,.pfx,.p12,.p7b,.p7c';
const MIME_TYPES = new Set([
  'application/x-x509-ca-cert',
  'application/x-x509-user-cert',
  'application/pkix-cert',
  'application/x-pem-file',
  'application/pkcs7-mime',
  'application/x-pkcs7-certificates',
  'application/x-pkcs12',
  'text/plain',
]);
/** What dropping takes: certificate files, and the files people mistake for them (so they are refused with a reason). */
const CERT_FILES: FileKinds = {
  accepts: (file) => file.type === '' || MIME_TYPES.has(file.type) || /\.(?:pem|crt|cer|der|cert|ca-bundle|txt|pfx|p12|p7b|p7c|key|csr|crl)$/i.test(file.name),
  get name() {
    return S.tool.certificate.files;
  },
};

/** SANs shown before "and N more": a certificate for hundreds of domains stays readable. */
const NAMES_SHOWN = 50;
/** Cards shown before "Show all": a whole CA bundle is over a hundred. */
const CARDS_SHOWN = 50;

const size = (bytes: number) => formatBytes(bytes, dateLocale());

/** The clock, read again every `everyMs`, so "expires in 3 hours" stays true while the tool is open. */
function useNow(everyMs: number): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), everyMs);
    return () => clearInterval(id);
  }, [everyMs]);
  return now;
}

function problemText(p: DerProblem): string {
  const t = S.tool.certificate.problems;
  switch (p.code) {
    case 'truncated':
    case 'overrun':
      return t[p.code](p.need, p.have);
    case 'indefinite':
    case 'hugeLength':
    case 'longLength':
    case 'badTag':
    case 'tooDeep':
      return t[p.code];
    case 'unexpected':
      return t.unexpected(p.expected, p.found);
    case 'missing':
      return t.missing(p.expected);
    case 'extra':
      return t.extra(p.count);
    case 'badValue':
      if (p.type === 'INTEGER') return t.badInteger;
      if (p.type === 'version') return t.badVersion;
      return /String$/.test(p.type) ? t.badText(p.type) : t.badValue(p.type);
    case 'badTime':
      return t.badTime(p.text);
  }
}

/** An entry's error in words; `input` is the pasted text, for where a bad base64 character is. */
function errorText(error: EntryError, input: string, block: boolean): string {
  const e = S.tool.certificate.errors;
  switch (error.code) {
    case 'damaged':
      return e.at(error.problem.at, error.field, problemText(error.problem));
    case 'refused':
      return error.what === 'otherPem' ? e.otherPem(error.label ?? '') : e[error.what];
    case 'badChar': {
      const { line, column } = position(input, error.index);
      return S.tools.errorAt(line, column, S.tool.base64Text.errors.badChar(error.char));
    }
    case 'badLength':
      return S.tool.base64Text.errors.badLength;
    case 'empty':
      return block ? e.emptyBlock : e.emptyFile;
    case 'noEnd':
      return e.noEnd(error.label);
    case 'trailing':
      return e.trailing(error.at, error.count);
    case 'notDer':
      return e.notDer(error.first.toString(16).padStart(2, '0').toUpperCase());
    case 'notFound':
      return e.notFound;
    case 'tooBig':
      return e.tooBig(size(error.size));
  }
}

function Badge({ tone, children }: { tone: string; children: ReactNode }) {
  return <span className={cn('wd-text-badge inline-block rounded-swash px-1h py-half text-on-highlight', tone)}>{children}</span>;
}

const BADGE_TONE: Record<ValidityStatus, string> = {
  notYet: 'bg-highlight-red',
  valid: 'bg-highlight-green',
  expiring: 'bg-highlight-orange',
  expired: 'bg-highlight-red',
};
const STATUS_TONE: Record<ValidityStatus, string> = {
  notYet: 'text-danger',
  valid: 'text-ink-muted',
  expiring: 'text-pen-orange',
  expired: 'text-danger',
};

/**
 * One line of a card: its name, what it says, and a copy button when it is worth copying. The paddings put the first
 * line of text level with the middle of the button, and keep rows with and without one the same height.
 */
function Row({ label, critical, copy, children }: { label: string; critical?: boolean; copy?: { text: string; label: string }; children: ReactNode }) {
  return (
    <div className="flex flex-wrap items-start gap-x-4 border-b-thin border-ink-faint py-half last:border-b-0">
      <dt className="wd-text-pencil-note w-48 shrink-0 pt-1h text-ink-muted">
        {label}
        {critical && <span> · {S.tool.certificate.critical}</span>}
      </dt>
      <dd className="wd-text-body min-w-0 flex-1 break-words py-1h text-ink">{children}</dd>
      {copy && <CopyIconButton text={copy.text} label={copy.label} />}
    </div>
  );
}

/** A note under a value: muted, or in a warning colour. */
const Note = ({ tone = 'text-ink-muted', children }: { tone?: string; children: ReactNode }) => <span className={cn('wd-text-caption block', tone)}>{children}</span>;

/** A name's attributes, most specific first ("CN www.example.com  O Example  C VN"). */
function NameValue({ name }: { name: Name }) {
  const attributes = name.rdns
    .slice()
    .reverse()
    .flatMap((rdn) => rdn.slice().reverse());
  if (attributes.length === 0) return <span className="text-ink-muted">{S.tool.certificate.noSubject}</span>;
  return (
    <span className="flex flex-wrap gap-x-4">
      {attributes.map((a, i) => (
        <span key={i} className="min-w-0">
          <span className="wd-text-code text-ink-muted">{a.name}</span> {visible(a.value)}
        </span>
      ))}
    </span>
  );
}

/** A general name as a kind and a value ("DNS", "www.example.com"). */
function generalName(n: GeneralName): [string, string] {
  const t = S.tool.certificate.generalName;
  switch (n.type) {
    case 'other':
      return n.oid === UPN && n.value !== null ? [t.upn, n.value] : [t.other, n.value === null ? n.oid : `${n.oid}: ${n.value}`];
    case 'x400':
    case 'edi':
      return [t[n.type], ''];
    default:
      return [t[n.type], n.value];
  }
}

/** General names in a wrapping list; past NAMES_SHOWN, the rest behind "and N more". */
function NameList({ names }: { names: GeneralName[] }) {
  const t = S.tool.certificate;
  const [all, setAll] = useState(false);
  const shown = all ? names : names.slice(0, NAMES_SHOWN);
  return (
    <>
      <ul className="flex flex-wrap gap-x-4">
        {shown.map((n, i) => {
          const [kind, value] = generalName(n);
          return (
            <li key={i} className="min-w-0 break-all">
              <span className="wd-text-pencil-note text-ink-muted">{kind}</span> <span className="wd-text-code">{visible(value)}</span>
            </li>
          );
        })}
      </ul>
      {names.length > NAMES_SHOWN && <PaneButton onClick={() => setAll(!all)}>{all ? t.fewer : t.more(names.length - NAMES_SHOWN)}</PaneButton>}
    </>
  );
}

/** Values one per line, in code type (URLs, policy OIDs). */
const Lines = ({ values }: { values: string[] }) => (
  <span className="flex flex-col">
    {values.map((v, i) => (
      <span key={i} className="wd-text-code break-all">
        {visible(v)}
      </span>
    ))}
  </span>
);

function keyText(key: PublicKey): string {
  const k = S.tool.certificate.key;
  switch (key.type) {
    case 'rsa':
      return (key.pss ? k.rsaPss : k.rsa)(key.bits, key.exponent);
    case 'ec':
      if (key.curve) return k.ec(key.curve, key.bits);
      if (key.curveOid) return k.ec(key.curveOid, key.bits);
      return key.explicit ? k.ecExplicit(key.bits) : k.ecUnnamed;
    case 'dsa':
      return k.dsa(key.bits);
    case 'named':
      return key.name;
    case 'other':
      return k.other(key.oid);
  }
}

const weakKey = (key: PublicKey) => (key.type === 'rsa' || key.type === 'dsa') && key.bits !== null && key.bits < 2048;

/** A labelled list of named things (key usages, purposes): the words, then the technical name. */
const Named = ({ items }: { items: { label: string | null; code: string }[] }) => (
  <span className="flex flex-wrap gap-x-4">
    {items.map((item, i) => (
      <span key={i}>
        {item.label && <>{item.label} </>}
        <span className="wd-text-code text-ink-muted">{item.code}</span>
      </span>
    ))}
  </span>
);

type Of<K extends ExtensionValue['kind']> = Extract<Extension, { kind: K }>;

/** The extensions worth reading, each in its row, then the others by name. */
function ExtensionRows({ cert }: { cert: Certificate }) {
  const t = S.tool.certificate;
  const find = <K extends ExtensionValue['kind']>(kind: K) => cert.extensions.find((e) => e.kind === kind) as Of<K> | undefined;
  const san = find('subjectAltName');
  const ian = find('issuerAltName');
  const ku = find('keyUsage');
  const eku = find('extKeyUsage');
  const bc = find('basicConstraints');
  const ski = find('subjectKeyIdentifier');
  const aki = find('authorityKeyIdentifier');
  const crl = find('crlDistributionPoints');
  const aia = find('authorityInfoAccess');
  const policies = find('certificatePolicies');
  const sct = find('sct');
  const others = cert.extensions.filter((e) => e.kind === 'other');
  const unreadable = cert.extensions.filter((e): e is Of<'unreadable'> => e.kind === 'unreadable');
  const access = (method: string) => aia?.access.filter((a) => a.method === method).map((a) => generalName(a.location)[1]) ?? [];
  const ocsp = access('ocsp');
  const caIssuers = access('caIssuers');

  return (
    <>
      {san && (
        <Row label={t.rows.altNames} critical={san.critical} copy={{ text: san.names.map((n) => generalName(n)[1]).join('\n'), label: t.copy(t.rows.altNames) }}>
          <NameList names={san.names} />
        </Row>
      )}
      {ian && (
        <Row label={t.rows.issuerAltNames} critical={ian.critical}>
          <NameList names={ian.names} />
        </Row>
      )}
      {ku && (
        <Row label={t.rows.keyUsage} critical={ku.critical}>
          <Named items={ku.usages.map((u) => ({ label: t.keyUsages[u], code: u }))} />
        </Row>
      )}
      {eku && (
        <Row label={t.rows.extKeyUsage} critical={eku.critical}>
          <Named items={eku.purposes.map((p) => (p.name ? { label: t.purposes[p.name] ?? null, code: p.name } : { label: null, code: p.oid }))} />
        </Row>
      )}
      {bc && (
        <Row label={t.rows.basicConstraints} critical={bc.critical}>
          {bc.ca ? `${t.basic.ca}; ${bc.pathLen === null ? t.basic.noPathLen : t.basic.pathLen(bc.pathLen)}` : t.basic.endEntity}
        </Row>
      )}
      {ski && (
        <Row label={t.rows.subjectKeyId} critical={ski.critical}>
          <span className="wd-text-code break-all">{ski.id}</span>
        </Row>
      )}
      {aki && (aki.id || aki.issuer.length > 0 || aki.serial) && (
        <Row label={t.rows.authorityKeyId} critical={aki.critical}>
          {aki.id && <span className="wd-text-code block break-all">{aki.id}</span>}
          {(aki.issuer.length > 0 || aki.serial) && <Note>{t.akiIssuer(aki.issuer.map((n) => generalName(n)[1]).join(', '), aki.serial)}</Note>}
        </Row>
      )}
      {crl && crl.names.length > 0 && (
        <Row label={t.rows.crl} critical={crl.critical}>
          <Lines values={crl.names.map((n) => generalName(n)[1])} />
        </Row>
      )}
      {ocsp.length > 0 && (
        <Row label={t.rows.ocsp} critical={aia?.critical}>
          <Lines values={ocsp} />
        </Row>
      )}
      {caIssuers.length > 0 && (
        <Row label={t.rows.caIssuers} critical={aia?.critical}>
          <Lines values={caIssuers} />
        </Row>
      )}
      {policies && (
        <Row label={t.rows.policies} critical={policies.critical}>
          <span className="flex flex-col">
            {policies.policies.map((p, i) => (
              <span key={i}>
                <span className="wd-text-code">{p.oid}</span>
                {p.name && t.policyNames[p.name] && <span className="text-ink-muted"> {t.policyNames[p.name]}</span>}
                {p.cps.map((uri) => (
                  <Note key={uri}>{t.cps(visible(uri))}</Note>
                ))}
              </span>
            ))}
          </span>
        </Row>
      )}
      {sct && (
        <Row label={t.rows.sct} critical={sct.critical}>
          {t.sct(sct.count)}
        </Row>
      )}
      {unreadable.map((e) => (
        <Row key={e.oid} label={e.name ?? e.oid} critical={e.critical}>
          <span className="text-danger">{t.unreadable(e.problem.at, problemText(e.problem))}</span>
        </Row>
      ))}
      {others.length > 0 && (
        <Row label={t.rows.other}>
          <span className="flex flex-col">
            {others.map((e) => (
              <span key={e.oid}>
                <span className="wd-text-code">{e.name ?? e.oid}</span>
                {e.name && <span className="wd-text-code text-ink-muted"> {e.oid}</span>}
                {e.critical && <span className="text-ink-muted"> · {t.critical}</span>}
              </span>
            ))}
          </span>
        </Row>
      )}
    </>
  );
}

const utcText = (date: Date) => `${date.toISOString().slice(0, 19).replace('T', ' ')} UTC`;

/** Where this certificate's issuer is in the list (`issuer`, see logic's `issuers`), in words. */
function chainText(index: number, total: number, issuer: number | null | undefined): { text: string; tone: string } | null {
  const c = S.tool.certificate.chain;
  if (issuer === undefined || total < 2) return null;
  if (issuer === index + 1) return { text: c.next, tone: 'text-ink-muted' };
  if (issuer !== null) return { text: c.other(issuer + 1), tone: 'text-pen-orange' };
  return index === total - 1 ? { text: c.last, tone: 'text-ink-muted' } : { text: c.none, tone: 'text-pen-orange' };
}

function CertificateCard({ cert, index, total, issuer, now }: { cert: Certificate; index: number; total: number; issuer: number | null | undefined; now: number }) {
  const t = S.tool.certificate;
  const status = validity(cert.notBefore, cert.notAfter, now);
  const rel = new Intl.RelativeTimeFormat(dateLocale(), { numeric: 'auto' }).format(...relativeUnit(status.ms));
  const dates = new Intl.DateTimeFormat(dateLocale(), { dateStyle: 'medium', timeStyle: 'long' });
  const basic = cert.extensions.find((e) => e.kind === 'basicConstraints') as Of<'basicConstraints'> | undefined;
  // The subject's common name, else (a certificate named only by its SANs) the first DNS name, else the whole subject.
  const dns = (cert.extensions.find((e) => e.kind === 'subjectAltName') as Of<'subjectAltName'> | undefined)?.names.find((n) => n.type === 'dns');
  const title = visible(nameAttribute(cert.subject, 'CN') ?? (dns?.type === 'dns' ? dns.value : cert.subject.text)) || t.noSubject;
  const chain = chainText(index, total, issuer);
  const signature = cert.signature.hash ? t.pssHash(cert.signature.name ?? cert.signature.oid, cert.signature.hash) : (cert.signature.name ?? cert.signature.oid);

  return (
    <article aria-label={title} className="flex flex-col gap-2 rounded-sketch-2 bg-surface-sunken px-4 py-3">
      <header className="flex flex-wrap items-center gap-x-3 gap-y-1">
        {total > 1 && <span className="wd-text-pencil-note text-ink-muted">{t.position(index + 1, total)}</span>}
        <h3 className="wd-text-body-strong min-w-0 break-words text-ink">{title}</h3>
        <Badge tone={BADGE_TONE[status.status]}>{t.badge[status.status]}</Badge>
        {basic?.ca && <Badge tone="bg-highlight-blue">{t.badge.ca}</Badge>}
        {cert.selfIssued && <Badge tone="bg-highlight-pencil">{t.badge.selfSigned}</Badge>}
        <span className="wd-text-pencil-note text-ink-muted">{t.meta(cert.version, size(cert.der.length))}</span>
        <span className="ml-auto">
          <CopyButton text={toPem(cert.der)} label={t.copyPem} />
        </span>
      </header>
      {chain && <p className={cn('wd-text-caption', chain.tone)}>{chain.text}</p>}
      <dl className="flex flex-col">
        <Row label={t.rows.subject} copy={{ text: cert.subject.text, label: t.copy(t.rows.subject) }}>
          <NameValue name={cert.subject} />
        </Row>
        <Row label={t.rows.issuer} copy={{ text: cert.issuer.text, label: t.copy(t.rows.issuer) }}>
          <NameValue name={cert.issuer} />
        </Row>
        <Row label={t.rows.validity}>
          <span className="block" title={utcText(cert.notBefore)}>
            {t.from(dates.format(cert.notBefore))}
          </span>
          <span className="block" title={utcText(cert.notAfter)}>
            {t.until(dates.format(cert.notAfter))}
          </span>
          <Note tone={STATUS_TONE[status.status]}>{t.status[status.status](rel)}</Note>
        </Row>
        <Row label={t.rows.serial} copy={{ text: cert.serial.hex, label: t.copy(t.rows.serial) }}>
          <span className="wd-text-code break-all">{cert.serial.hex}</span>
          {cert.serial.decimal !== null && cert.serial.decimal.length > 1 && <Note>{t.decimal(cert.serial.decimal)}</Note>}
          {cert.serial.negative && <Note tone="text-pen-orange">{t.negativeSerial}</Note>}
        </Row>
        <Row label={t.rows.publicKey}>
          {keyText(cert.publicKey)}
          {weakKey(cert.publicKey) && <Note tone="text-danger">{t.key.weak}</Note>}
        </Row>
        <Row label={t.rows.signature}>
          <span className="wd-text-code">{signature}</span>
          {isWeakSignature(cert.signature.oid) && !cert.selfIssued && <Note tone="text-danger">{t.weakSignature}</Note>}
          {cert.signatureMismatch && <Note tone="text-danger">{t.signatureMismatch}</Note>}
        </Row>
        <ExtensionRows cert={cert} />
        <Row label={t.rows.sha256} copy={{ text: cert.sha256, label: t.copy(t.rows.sha256) }}>
          <span className="wd-text-code break-all">{cert.sha256}</span>
        </Row>
        <Row label={t.rows.sha1} copy={{ text: cert.sha1, label: t.copy(t.rows.sha1) }}>
          <span className="wd-text-code break-all">{cert.sha1}</span>
        </Row>
      </dl>
    </article>
  );
}

/** A block or certificate that could not be read, among others that could. */
function ErrorCard({ entry, index, total, input }: { entry: Entry & { ok: false }; index: number; total: number; input: string }) {
  const t = S.tool.certificate;
  const heading = [t.position(index + 1, total), entry.source.line !== null ? t.line(entry.source.line) : null].filter(Boolean).join(' · ');
  return (
    <article aria-label={heading} className="flex flex-col gap-1 rounded-sketch-2 bg-surface-sunken px-4 py-3">
      <h3 className="wd-text-pencil-note text-ink-muted">{heading}</h3>
      <p className="wd-text-body whitespace-pre-wrap text-danger">{errorText(entry.error, input, entry.source.block !== null)}</p>
    </article>
  );
}

/**
 * Certificate: X.509 certificates from pasted PEM (anywhere in a text), base64 or hex DER, or a .pem / .crt / .cer /
 * .der file; one card per certificate with its names, validity, key, extensions and fingerprints, and how a chain
 * links up. Only read: no signature is checked. Keys, requests and bundles that aren't certificates are refused with
 * what to do instead.
 */
export default function CertificateTool() {
  const t = S.tool.certificate;
  const [state, patch] = useToolState('certificate', DEFAULTS);
  const input = useDeferredValue(state.input);
  const file = state.file;
  const entries = useMemo(() => (file ? readFile(file.name, file.bytes, file.size) : readText(input)), [file, input]);
  const links = useMemo(() => (entries ? issuers(entries) : []), [entries]);
  const now = useNow(60_000);
  const [showAll, setShowAll] = useState(false);

  const open = async (picked: File) => {
    if (picked.size > MAX_FILE_BYTES || isPfxName(picked.name)) {
      // Refused for its size or its name: its bytes are not needed.
      patch({ input: '', file: { name: picked.name, size: picked.size, bytes: new Uint8Array() } });
      return;
    }
    let bytes: Uint8Array;
    try {
      bytes = await readFileBytes(picked);
    } catch {
      toast({ title: t.errors.readFailed, variant: 'error' });
      return;
    }
    // Text (PEM, base64) goes into the box, where it can be seen and edited; binary DER is kept as bytes.
    const text = looksLikeDer(bytes) ? null : fileText(bytes);
    if (text !== null) patch({ input: text, file: null });
    else patch({ input: '', file: { name: picked.name, size: bytes.length, bytes } });
  };

  // One problem with the whole input is said under it; with several entries, each gets its card.
  const only = entries?.length === 1 && !entries[0].ok ? entries[0] : null;
  const onlyError = only && !only.ok ? errorText(only.error, input, only.source.block !== null) : undefined;
  const cards = entries && !only ? entries : [];
  const certCount = cards.filter((e) => e.ok).length;
  const shown = showAll ? cards : cards.slice(0, CARDS_SHOWN);

  return (
    <div className="flex flex-col gap-4">
      <DropZone onFiles={(files) => void open(files[0])} kinds={CERT_FILES}>
        <TextPane
          label={t.input}
          value={state.input}
          onChange={(text) => patch({ input: text, file: null })}
          placeholder={t.placeholder}
          sample={SAMPLE}
          rows={8}
          wrap={false}
          error={file ? undefined : onlyError}
          hint={t.hint}
          actions={<OpenFileButton variant="quiet" accept={ACCEPT} onFile={(picked) => void open(picked)} />}
        />
      </DropZone>
      {file && (
        <div className="flex flex-col gap-1">
          <div className="flex flex-wrap items-center gap-3">
            <FileInfo file={file} />
            <PaneButton onClick={() => patch({ file: null })}>{S.tools.clear}</PaneButton>
          </div>
          {onlyError && (
            <p role="alert" className="wd-text-body whitespace-pre-wrap text-danger">
              {onlyError}
            </p>
          )}
        </div>
      )}
      {cards.length > 0 && (
        <section aria-label={t.count(certCount)} className="flex flex-col gap-3">
          <p className="wd-text-caption text-ink-muted">
            {t.count(certCount)} · {t.notVerified}
          </p>
          {shown.map((entry, i) =>
            entry.ok ? (
              <CertificateCard key={i} cert={entry.cert} index={i} total={cards.length} issuer={links[i]} now={now} />
            ) : (
              <ErrorCard key={i} entry={entry} index={i} total={cards.length} input={input} />
            ),
          )}
          {shown.length < cards.length && (
            <div>
              <Button onClick={() => setShowAll(true)}>{t.showAll(cards.length)}</Button>
            </div>
          )}
        </section>
      )}
    </div>
  );
}
