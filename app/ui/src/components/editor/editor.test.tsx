import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
const { mockApi, resetMockApi } = await import('@/test/mockApi');
const { MarkdownEditor } = await import('./MarkdownEditor');

beforeEach(() => resetMockApi());

describe('MarkdownEditor', () => {
  it('renders prose (GFM) without raw HTML, and opens links in the system browser', () => {
    const md = '## Việc cần làm\n- [x] Đã xong\n- [ ] Chưa xong\n\n<script>alert(1)</script><b>raw</b>\n\nXem [tài liệu](https://example.com/docs).';
    const { container } = render(<MarkdownEditor label="Description" value={md} onSave={() => {}} />);
    expect(screen.getByRole('heading', { name: 'Việc cần làm' })).toBeInTheDocument();
    expect(container.querySelector('script')).toBeNull();
    expect(container.querySelector('b')).toBeNull();
    expect(container.querySelectorAll('li')).toHaveLength(2);
    fireEvent.click(screen.getByRole('link', { name: 'tài liệu' }));
    expect(mockApi.openUrl).toHaveBeenCalledWith('https://example.com/docs');
    // Clicking a link doesn't start editing.
    expect(screen.queryByRole('textbox')).toBeNull();
  });

  it('click → textarea; blur saves only when changed', () => {
    const onSave = vi.fn();
    render(<MarkdownEditor label="Description" value="Ghi chú" onSave={onSave} />);
    fireEvent.click(screen.getByRole('button', { name: 'Edit description' }));
    const area = screen.getByRole('textbox', { name: 'Description' });
    fireEvent.blur(area);
    expect(onSave).not.toHaveBeenCalled();

    fireEvent.keyDown(screen.getByRole('button', { name: 'Edit description' }), { key: 'Enter' });
    fireEvent.change(screen.getByRole('textbox', { name: 'Description' }), { target: { value: 'Ghi chú **mới**' } });
    fireEvent.blur(screen.getByRole('textbox', { name: 'Description' }));
    expect(onSave).toHaveBeenCalledWith('Ghi chú **mới**');
  });

  it('shows the placeholder when empty', () => {
    render(<MarkdownEditor label="Description" value="" placeholder="Add notes…" onSave={() => {}} />);
    expect(screen.getByText('Add notes…')).toBeInTheDocument();
  });

  it('page variant: the caret lands in the clicked block; changes and blur are reported for autosave', () => {
    const md = '# Tiêu đề\n\nĐoạn một.\n\n- mục **một**\n- mục hai';
    const onChange = vi.fn();
    const onBlur = vi.fn();
    const onSave = vi.fn();
    render(<MarkdownEditor variant="page" label="Note" value={md} onSave={onSave} onChange={onChange} onBlur={onBlur} hint="Saved as you type." />);
    fireEvent.click(screen.getByText('mục hai'));
    const area = screen.getByRole('textbox', { name: 'Note' }) as HTMLTextAreaElement;
    expect(area).toHaveFocus();
    expect(area.selectionStart).toBe(md.indexOf('mục hai'));
    expect(screen.getByText('Saved as you type.')).toBeInTheDocument();

    fireEvent.change(area, { target: { value: `${md}\n- mục ba` } });
    expect(onChange).toHaveBeenCalledWith(`${md}\n- mục ba`);
    fireEvent.blur(area);
    expect(onBlur).toHaveBeenCalledTimes(1);
    expect(onSave).toHaveBeenCalledWith(`${md}\n- mục ba`);
  });

  it('page variant: Enter starts at the top; switching windows keeps editing', () => {
    const onSave = vi.fn();
    const onBlur = vi.fn();
    render(<MarkdownEditor variant="page" label="Note" value={'Một\n\nHai'} onSave={onSave} onBlur={onBlur} />);
    fireEvent.keyDown(screen.getByRole('button', { name: 'Edit note' }), { key: 'Enter' });
    const area = screen.getByRole('textbox', { name: 'Note' }) as HTMLTextAreaElement;
    expect(area.selectionStart).toBe(0);
    fireEvent.change(area, { target: { value: 'Một\n\nHai ba' } });
    const hasFocus = vi.spyOn(document, 'hasFocus').mockReturnValue(false);
    fireEvent.blur(area);
    hasFocus.mockRestore();
    expect(onSave).toHaveBeenCalledWith('Một\n\nHai ba');
    expect(onBlur).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('textbox', { name: 'Note' })).toBe(area);
  });
});
