import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
const { mockApi, resetMockApi } = await import('@/test/mockApi');
const { useTools } = await import('../store');
const { default: MarkdownTool } = await import('./View');

beforeEach(() => {
  window.localStorage.clear();
  useTools.setState({ states: {} });
  resetMockApi();
});

describe('the Markdown Preview tool', () => {
  it('renders the example as Notes does, with its word count', () => {
    render(<MarkdownTool />);
    expect(screen.getByText('The preview shows here as you type.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Example' }));
    expect(screen.getByRole('heading', { name: 'Trip plan' })).toBeInTheDocument();
    expect(screen.getByRole('table')).toBeInTheDocument();
    expect(screen.getByText(/^\d+ words$/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('link', { name: 'link' }));
    expect(mockApi.openUrl).toHaveBeenCalledWith('https://commonmark.org/help/');
  });

  it('copies the HTML of the document', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    render(<MarkdownTool />);
    fireEvent.change(screen.getByLabelText('Markdown'), { target: { value: '# Hi\n\n<b>raw</b> *there*' } });
    fireEvent.click(screen.getByRole('button', { name: 'Copy HTML' }));
    expect(writeText).toHaveBeenCalledWith('<h1>Hi</h1>\n<p>raw <em>there</em></p>');
    expect(await screen.findByRole('button', { name: 'Copied' })).toBeInTheDocument();
  });

  it('shows the preview alone when asked to', () => {
    render(<MarkdownTool />);
    fireEvent.click(screen.getByRole('button', { name: 'Preview only' }));
    expect(screen.queryByLabelText('Markdown')).toBeNull();
    expect(screen.getByText(/^Nothing to show yet/)).toBeInTheDocument();
  });
});
