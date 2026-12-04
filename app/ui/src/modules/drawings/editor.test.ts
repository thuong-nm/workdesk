import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppliedChanges, DrawingElement, ElementChanges } from '@/lib/api';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));

const { mockApi, resetMockApi } = await import('@/test/mockApi');
const { useEditor, resetEditorForTests, stacked } = await import('./editorStore');
const { cloneElements, restack, withInnerConnectors } = await import('./actions');

const drawing = { id: 'd1', title: 'Flow', pinned: false, createdAt: 1, updatedAt: 1, deleted: false, elementCount: 0 };

const el = (id: string, over: Partial<DrawingElement> = {}): DrawingElement => ({
  id,
  kind: 'shape',
  shape: 'rect',
  sortKey: 'V',
  groupId: '',
  geometry: { x: 0, y: 0, w: 100, h: 50 },
  style: {},
  text: '',
  binding: {},
  createdAt: 1,
  updatedAt: 1,
  deleted: false,
  ...over,
});

const arrow = (id: string, from: string, to: string) =>
  el(id, { kind: 'connector', shape: '', sortKey: 'X', geometry: { points: [[0, 0], [1, 1]] }, binding: { from: { element: from }, to: { element: to } } });

/** Every apply call's upserts, by id → deleted. */
const writes = () =>
  mockApi.drawingsApply.mock.calls.flatMap(([, changes]) => (changes as ElementChanges).upserts.map((u) => [u.id, u.deleted] as const));

async function openWith(elements: DrawingElement[]) {
  mockApi.drawingsOpen.mockResolvedValue({ drawing, elements });
  await useEditor.getState().open('d1');
}

beforeEach(() => {
  resetMockApi();
  resetEditorForTests();
  useEditor.getState().close();
  mockApi.drawingsApply.mockImplementation(async (): Promise<AppliedChanges> => ({ drawing, erased: [] }));
});

describe('editor store', () => {
  it('shows a change at once, writes it in the background, and undoes / redoes it as ordinary writes', async () => {
    await openWith([el('a')]);
    const moved = { ...useEditor.getState().elements.a, geometry: { x: 40, y: 0, w: 100, h: 50 } };
    useEditor.getState().commit([moved]);
    expect(useEditor.getState().elements.a.geometry.x).toBe(40);
    await useEditor.getState().flush();
    expect(mockApi.drawingsApply).toHaveBeenCalledWith('d1', { upserts: [expect.objectContaining({ id: 'a', deleted: false })], erase: [] });

    useEditor.getState().undo();
    expect(useEditor.getState().elements.a.geometry.x).toBe(0);
    useEditor.getState().redo();
    expect(useEditor.getState().elements.a.geometry.x).toBe(40);
    await useEditor.getState().flush();
    expect(mockApi.drawingsApply).toHaveBeenCalledTimes(3);
  });

  it('erases connectors with the shape they are bound to, as one undo step written as deleted copies', async () => {
    await openWith([el('a'), el('b', { sortKey: 'W' }), arrow('c', 'a', 'b')]);
    useEditor.getState().commit([], ['b']);
    expect(Object.keys(useEditor.getState().elements)).toEqual(['a']);
    await useEditor.getState().flush();
    expect(writes()).toEqual(expect.arrayContaining([['b', true], ['c', true]]));
    useEditor.getState().undo();
    expect(Object.keys(useEditor.getState().elements).sort()).toEqual(['a', 'b', 'c']);
  });

  it('writes nothing and keeps no undo step for a gesture that changed nothing', async () => {
    await openWith([el('a')]);
    const before = new Map([['a', useEditor.getState().elements.a]]);
    useEditor.getState().live([{ ...useEditor.getState().elements.a }]);
    useEditor.getState().commit([useEditor.getState().elements.a], [], before);
    await useEditor.getState().flush();
    expect(mockApi.drawingsApply).not.toHaveBeenCalled();
    expect(useEditor.getState().canUndo).toBe(false);
  });

  it('keeps what it has not written yet when another process changed the drawing', async () => {
    await openWith([el('a'), el('b', { sortKey: 'W' })]);
    let release: () => void = () => {};
    mockApi.drawingsApply.mockImplementationOnce(() => new Promise((r) => (release = () => r({ drawing, erased: [] }))));
    useEditor.getState().commit([{ ...useEditor.getState().elements.a, text: 'mine' }]);
    // Claude renames "b" and, meanwhile, the database still has the old "a".
    mockApi.drawingsGet.mockResolvedValue({ drawing, elements: [el('a'), el('b', { sortKey: 'W', text: 'from Claude' })] });
    await useEditor.getState().refresh();
    expect(useEditor.getState().elements.a.text).toBe('mine');
    expect(useEditor.getState().elements.b.text).toBe('from Claude');
    release();
    await useEditor.getState().flush();
  });

  it('shows the gone state when the drawing went to the trash elsewhere', async () => {
    await openWith([el('a')]);
    mockApi.drawingsGet.mockResolvedValue({ drawing: { ...drawing, deleted: true }, elements: [] });
    await useEditor.getState().refresh();
    expect(useEditor.getState().status).toBe('gone');
  });
});

describe('editing commands', () => {
  it('copies elements with new ids on top, rebinding connectors to the copies', async () => {
    await openWith([el('a'), el('b', { sortKey: 'W' }), arrow('c', 'a', 'b')]);
    const all = useEditor.getState().elements;
    const picked = withInnerConnectors([all.a, all.b], all);
    expect(picked.map((e) => e.id)).toEqual(['a', 'b', 'c']);
    const copies = cloneElements(picked, 20, 20);
    const ids = new Set(copies.map((c) => c.id));
    expect(ids.has('a')).toBe(false);
    const c = copies.find((x) => x.kind === 'connector')!;
    expect(ids.has((c.binding.from as { element: string }).element)).toBe(true);
    expect(copies.every((x) => x.sortKey > 'X')).toBe(true);
    expect(copies.find((x) => x.text === '' && x.kind === 'shape')!.geometry.x).toBe(20);
  });

  it('moves the selection in the stacking order', async () => {
    await openWith([el('a', { sortKey: 'A' }), el('b', { sortKey: 'B' }), el('c', { sortKey: 'C' })]);
    useEditor.getState().select(['a']);
    restack('front');
    expect(stacked(useEditor.getState().elements).map((e) => e.id)).toEqual(['b', 'c', 'a']);
    restack('backward');
    expect(stacked(useEditor.getState().elements).map((e) => e.id)).toEqual(['b', 'a', 'c']);
    restack('back');
    expect(stacked(useEditor.getState().elements).map((e) => e.id)).toEqual(['a', 'b', 'c']);
  });

  it('draws highlighter strokes under everything else', () => {
    const h = el('h', { kind: 'stroke', shape: 'highlighter', sortKey: 'z' });
    expect(stacked({ a: el('a'), h }).map((e) => e.id)).toEqual(['h', 'a']);
  });
});
