import { beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { base64ToBytes } from '../lib/bytes';
import { useTools } from '../store';
import { KITCHEN_SINK_PEM, LONG_LIVED_PEM, PFX_BASE64, UTF8_PEM } from './fixtures';
import { INTERMEDIATE_PEM, LEAF_PEM, ROOT_PEM } from './sample';
import CertificateTool from './View';

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
});

const input = () => screen.getByLabelText('Certificates') as HTMLTextAreaElement;
const FAKE_KEY = '-----BEGIN PRIVATE KEY-----\nMC4CAQAwBQYDK2VwBCIEIAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n-----END PRIVATE KEY-----\n';

function openFile(container: HTMLElement, name: string, bytes: Uint8Array) {
  const fileInput = container.querySelector('input[type="file"]') as HTMLInputElement;
  fireEvent.change(fileInput, { target: { files: [new File([bytes as Uint8Array<ArrayBuffer>], name)] } });
}

const derOf = (pem: string) => {
  const r = base64ToBytes(pem.replace(/-----[^-]+-----/g, ''));
  if (!r.ok) throw new Error('bad test data');
  return r.bytes;
};

describe('the Certificate tool', () => {
  it('reads the example chain: a card per certificate, how they link, fingerprints', async () => {
    render(<CertificateTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    const cards = await screen.findAllByRole('article');
    expect(cards.map((c) => c.getAttribute('aria-label'))).toEqual(['www.example.com', 'Workdesk Example Intermediate CA', 'Workdesk Example Root CA']);
    expect(screen.getByText('3 certificates · Signatures are not verified here: there is no trust store and no revocation check.')).toBeInTheDocument();

    const leaf = within(cards[0]);
    expect(leaf.getByText('Issued by the next certificate.')).toBeInTheDocument();
    expect(leaf.getByText('63:67:F5:03:4E:5B:3F:37:50:27:45:AE:2C:BB:40:1C:83:53:7E:61:68:E8:26:E4:1E:8F:3F:01:DD:67:AA:EC')).toBeInTheDocument();
    expect(leaf.getByText('C4:24:65:A1:83:FF:53:47:6B:A6:6B:E9:01:18:E8:56:E9:D3:BA:0A')).toBeInTheDocument();
    expect(leaf.getByText('EC, curve P-256, 256 bits')).toBeInTheDocument();
    expect(leaf.getByText('2001:db8::10')).toBeInTheDocument();
    expect(leaf.getByText('http://ocsp.example.com')).toBeInTheDocument();
    expect(leaf.getByRole('button', { name: 'Copy PEM' })).toBeInTheDocument();
    expect(leaf.getByRole('button', { name: 'Copy SHA-256 fingerprint' })).toBeInTheDocument();

    const inter = within(cards[1]);
    expect(inter.getByText('CA')).toBeInTheDocument();
    expect(inter.getByText('A CA: it may sign certificates; no CA below it')).toBeInTheDocument();
    expect(inter.getByText('4096 in decimal')).toBeInTheDocument();

    const root = within(cards[2]);
    expect(root.getByText('Self-signed')).toBeInTheDocument();
    expect(root.getByText('RSA, 2048 bits, exponent 65537')).toBeInTheDocument();
    expect(root.queryByText('Issued by the next certificate.')).toBeNull();
  });

  it('shows a block it refuses among the certificates it reads', async () => {
    render(<CertificateTool />);
    fireEvent.change(input(), { target: { value: `${LEAF_PEM}${FAKE_KEY}${ROOT_PEM}` } });
    const cards = await screen.findAllByRole('article');
    expect(cards).toHaveLength(3);
    expect(cards[1]).toHaveAccessibleName('2 of 3 · line 22');
    expect(within(cards[1]).getByText(/^This is a private key, not a certificate\. Keep it secret/)).toBeInTheDocument();
    expect(within(cards[0]).getByText('The next certificate is not its issuer, and no other here is.')).toBeInTheDocument();
  });

  it('says under the box what is wrong when nothing could be read', async () => {
    render(<CertificateTool />);
    fireEvent.change(input(), { target: { value: FAKE_KEY } });
    expect(await screen.findByRole('alert')).toHaveTextContent('This is a private key, not a certificate.');
    expect(screen.queryByRole('article')).toBeNull();

    fireEvent.change(input(), { target: { value: LEAF_PEM.replace('UzELMAkG', 'UzEL!AkG') } });
    expect(await screen.findByRole('alert')).toHaveTextContent('Line 3, column 5: “!” is not base64.');

    fireEvent.change(input(), { target: { value: INTERMEDIATE_PEM.slice(0, 600) } });
    expect(await screen.findByRole('alert')).toHaveTextContent('The -----END CERTIFICATE----- line is missing.');
  });

  it('opens a DER file, and refuses a PFX with what to do instead', async () => {
    const { container } = render(<CertificateTool />);
    openFile(container, 'leaf.der', derOf(LEAF_PEM));
    expect(await screen.findByRole('article', { name: 'www.example.com' })).toBeInTheDocument();
    expect(screen.getByText('leaf.der · 904 bytes')).toBeInTheDocument();

    const pfx = base64ToBytes(PFX_BASE64);
    if (!pfx.ok) throw new Error('bad test data');
    openFile(container, 'identity.p12', pfx.bytes);
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'PFX/PKCS#12 needs a password, which this tool doesn’t take. Take the certificate out with “openssl pkcs12 -in file.pfx -nokeys -out cert.pem” and open that.',
    );
    expect(screen.queryByRole('article')).toBeNull();
  });

  it('shows the unusual: other names, constraints, SCTs, RSASSA-PSS, names in any script', async () => {
    render(<CertificateTool />);
    fireEvent.change(input(), { target: { value: KITCHEN_SINK_PEM + LONG_LIVED_PEM + UTF8_PEM } });
    const cards = await screen.findAllByRole('article');
    expect(cards.map((c) => c.getAttribute('aria-label'))).toEqual(['Kitchen Sink BMP Ä', 'Long-lived Test CA', 'Nguyễn Văn An 证书测试']);
    const sink = within(cards[0]);
    expect(sink.getByText('user@example.com')).toBeInTheDocument();
    expect(sink.getByText('CN=Dir Name,O=Dir Org,C=VN')).toBeInTheDocument();
    expect(sink.getByText('2 signed certificate timestamps')).toBeInTheDocument();
    expect(sink.getByText('nameConstraints')).toBeInTheDocument();
    expect(sink.getByText('1.2.3.4.5.6.7')).toBeInTheDocument();
    expect(sink.getByText('EC, curve secp256k1, 256 bits')).toBeInTheDocument();
    expect(within(cards[1]).getByText('RSASSA-PSS with SHA-384')).toBeInTheDocument();
    expect(within(cards[1]).getByText('RSA, 3072 bits, exponent 65537')).toBeInTheDocument();
    expect(within(cards[2]).getByText('123 in decimal')).toBeInTheDocument();
  });

  it('puts an opened PEM file in the box', async () => {
    const { container } = render(<CertificateTool />);
    openFile(container, 'root.crt', new TextEncoder().encode(ROOT_PEM));
    expect(await screen.findByRole('article', { name: 'Workdesk Example Root CA' })).toBeInTheDocument();
    expect(input().value).toBe(ROOT_PEM);
  });
});
