import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
const { mockApi, resetMockApi } = await import('@/test/mockApi');
const { useToasts } = await import('@/stores/toasts');
const { safeFileName, saveFilesToFolder } = await import('./files');

beforeEach(() => {
  resetMockApi();
  useToasts.setState({ toasts: [] });
});

const lastToast = () => useToasts.getState().toasts.at(-1);

describe('saving several files into a folder', () => {
  it('writes each one as a new file and says where they went', async () => {
    mockApi.pickFolder.mockResolvedValue('/home/me/Ảnh');
    const saved = await saveFilesToFolder([
      { name: 'one.png', data: new Uint8Array([1, 2]) },
      { name: 'two.jpg', data: new Blob([new Uint8Array([3])]) },
    ]);
    expect(saved).toBe(2);
    expect(mockApi.filesSaveToFolder).toHaveBeenNthCalledWith(1, '/home/me/Ảnh', 'one.png', new Uint8Array([1, 2]));
    expect(mockApi.filesSaveToFolder).toHaveBeenNthCalledWith(2, '/home/me/Ảnh', 'two.jpg', new Uint8Array([3]));
    expect(lastToast()?.title).toBe('Saved 2 files to Ảnh');
  });

  it('writes nothing when the dialog is cancelled', async () => {
    expect(await saveFilesToFolder([{ name: 'one.png', data: new Uint8Array() }])).toBe(0);
    expect(mockApi.filesSaveToFolder).not.toHaveBeenCalled();
    expect(lastToast()).toBeUndefined();
  });

  it('keeps going past a failure and reports it', async () => {
    mockApi.pickFolder.mockResolvedValue('C:\\Users\\me\\Pictures\\');
    mockApi.filesSaveToFolder.mockRejectedValueOnce({ code: 'invalid', message: 'Disk full.' });
    const saved = await saveFilesToFolder([
      { name: 'a.png', data: new Uint8Array() },
      { name: 'b.png', data: new Uint8Array() },
    ]);
    expect(saved).toBe(1);
    expect(lastToast()).toMatchObject({ title: 'Saved 1 of 2 files', description: 'Disk full.', variant: 'error' });
  });
});

describe('safeFileName', () => {
  it('keeps ordinary names and replaces what a system refuses', () => {
    expect(safeFileName('Bảng kê 2026.png')).toBe('Bảng kê 2026.png');
    expect(safeFileName('a/b\\c:d*e?.png')).toBe('a_b_c_d_e_.png');
    expect(safeFileName('name. . ')).toBe('name');
    expect(safeFileName('tab\there')).toBe('tab_here');
    expect(safeFileName('')).toBe('file');
    expect(safeFileName('...')).toBe('file');
  });
});
