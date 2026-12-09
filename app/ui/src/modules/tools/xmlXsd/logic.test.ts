// The report reader runs against real xmllint output: the Node build of the same xmllint-wasm the worker uses (it runs
// in Node, under jsdom too).
import { describe, expect, it } from 'vitest';
import { validateXML } from 'xmllint-wasm/index-node.js';
import { MAX_BYTES, readReport, schemaLocations, validateWith, type ValidateXml, type XsdInput } from './logic';

const SCHEMA = `<?xml version="1.0"?>
<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
  <xs:element name="order">
    <xs:complexType><xs:sequence>
      <xs:element name="id" type="xs:int"/>
      <xs:element name="price" type="xs:decimal"/>
    </xs:sequence></xs:complexType>
  </xs:element>
</xs:schema>`;

const check = (input: Partial<XsdInput>) => validateWith(validateXML as ValidateXml, { xml: '', schema: '', others: [], ...input });

describe('checking with xmllint', () => {
  it('says valid XML is valid, and well-formed XML without a schema is well-formed', async () => {
    expect(await check({ xml: '<order><id>1</id><price>9.5</price></order>', schema: SCHEMA })).toEqual({ kind: 'valid', schema: true, notes: [] });
    expect(await check({ xml: '<a>Xin chào 你好</a>' })).toEqual({ kind: 'valid', schema: false, notes: [] });
  });

  it('lists each way the XML breaks the schema, with its line', async () => {
    const r = await check({ xml: '<order>\n  <id>x</id>\n  <price>abc</price>\n  <extra/>\n</order>', schema: SCHEMA });
    expect(r.kind).toBe('invalid');
    if (r.kind !== 'invalid') return;
    expect(r.problems.map((p) => [p.where, p.line, p.kind])).toEqual([
      [{ file: 'xml' }, 2, 'Schemas validity error'],
      [{ file: 'xml' }, 3, 'Schemas validity error'],
      [{ file: 'xml' }, 4, 'Schemas validity error'],
    ]);
    expect(r.problems[0].message).toBe("Element 'id': 'x' is not a valid value of the atomic type 'xs:int'.");
    expect(r.problems[2].message).toBe("Element 'extra': This element is not expected.");
  });

  it('shows where XML stops being well-formed, with the text around it', async () => {
    const r = await check({ xml: '<order>\n  <id>1</ide>\n</order>', schema: SCHEMA });
    expect(r.kind).toBe('notWellFormed');
    if (r.kind !== 'notWellFormed') return;
    expect(r.problems[0]).toMatchObject({ where: { file: 'xml' }, line: 2, kind: 'parser error' });
    expect(r.problems[0].message).toMatch(/^Opening and ending tag mismatch: id line 2 and ide/);
    expect(r.problems[0].context).toEqual({ text: '  <id>1</ide>', caret: '             ^' });
    expect((await check({ xml: '   ' })).kind).toBe('notWellFormed');
  });

  it('blames the schema when it does not compile, and names a file it includes that is missing', async () => {
    const broken = await check({
      xml: '<order/>',
      schema: '<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">\n<xs:element name="a" type="xs:nope"/>\n</xs:schema>',
    });
    expect(broken).toMatchObject({ kind: 'badSchema', missing: [] });
    if (broken.kind === 'badSchema') expect(broken.problems[0]).toMatchObject({ where: { file: 'schema' }, line: 2, kind: 'Schemas parser error' });

    const including = '<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">\n<xs:include schemaLocation="types.xsd"/>\n<xs:element name="order" type="T"/>\n</xs:schema>';
    const missing = await check({ xml: '<order>5</order>', schema: including });
    expect(missing).toMatchObject({ kind: 'badSchema', missing: ['types.xsd'] });
    if (missing.kind === 'badSchema') expect(missing.problems.map((p) => p.kind)).not.toContain('warning');

    const types = { name: 'types.xsd', contents: '<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:simpleType name="T"><xs:restriction base="xs:int"/></xs:simpleType></xs:schema>' };
    expect(await check({ xml: '<order>5</order>', schema: including, others: [types] })).toMatchObject({ kind: 'valid', schema: true });
    const wrong = await check({ xml: '<order>five</order>', schema: including, others: [types] });
    expect(wrong.kind).toBe('invalid');
  });

  it('reads no file from the computer for an external entity', async () => {
    const r = await check({ xml: '<!DOCTYPE a [<!ENTITY x SYSTEM "file:///etc/passwd">]>\n<a>&x;</a>' });
    expect(r.kind).toBe('valid');
  });

  it('refuses what it would not check', async () => {
    expect(await check({ xml: 'x'.repeat(MAX_BYTES + 1) })).toEqual({ kind: 'tooBig', limit: MAX_BYTES });
    expect(await check({ xml: '<a/>', schema: SCHEMA, others: [{ name: '-evil.xsd', contents: '' }] })).toEqual({ kind: 'badName', name: '-evil.xsd' });
  });
});

describe('readReport', () => {
  it('turns a report it does not know into a failure, not a pass', () => {
    expect(readReport('', false, true, [])).toEqual({ kind: 'failed', message: '' });
    expect(readReport('document.xml validates\n', true, true, [])).toEqual({ kind: 'valid', schema: true, notes: [] });
  });

  it('keeps warnings on valid XML as notes, and lines it cannot place as they are', () => {
    const r = readReport('warning: failed to load external entity "a.dtd"\n', true, false, []);
    expect(r).toEqual({
      kind: 'valid',
      schema: false,
      notes: [{ where: { file: null }, line: null, kind: 'warning', message: 'failed to load external entity "a.dtd"', context: null }],
    });
  });

  it('places problems in the other schema files by name', () => {
    const r = readReport('types.xsd:3: element simpleType: Schemas parser error : bad\nWXS schema schema.xsd failed to compile\n', false, true, [
      { name: 'types.xsd', contents: '' },
    ]);
    expect(r).toEqual({
      kind: 'badSchema',
      missing: [],
      problems: [{ where: { file: 'other', name: 'types.xsd' }, line: 3, kind: 'Schemas parser error', message: 'bad', context: null }],
    });
  });
});

describe('schemaLocations', () => {
  it('finds the files a schema includes or imports, once each', () => {
    expect(
      schemaLocations(`<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
  <xs:include schemaLocation="types.xsd"/>
  <xsd:import namespace="urn:x" schemaLocation='common.xsd' />
  <include schemaLocation="types.xsd"/>
  <xs:element name="schemaLocation"/>
</xs:schema>`),
    ).toEqual(['types.xsd', 'common.xsd']);
    expect(schemaLocations('')).toEqual([]);
  });
});
