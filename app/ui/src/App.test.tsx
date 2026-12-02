import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/react';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));
const { resetMockApi } = await import('@/test/mockApi');
const { useBoard } = await import('@/modules/board/store');
const { useApp } = await import('@/stores/app');
const { MODULES } = await import('@/modules');
const { App } = await import('./App');

beforeEach(() => {
  resetMockApi();
  useBoard.setState(useBoard.getInitialState(), true);
  useApp.setState(useApp.getInitialState(), true);
});

describe('app shell', () => {
  it('lists the registered modules in the sidebar and shows the selected one', async () => {
    render(<App />);
    const nav = screen.getByRole('navigation', { name: 'Modules' });
    for (const m of MODULES) expect(within(nav).getByRole('button', { name: m.name })).toBeInTheDocument();
    expect(within(nav).getByRole('button', { name: 'Board' })).toHaveAttribute('aria-current', 'page');
    expect(await screen.findByText('Sửa lỗi tiếng Việt')).toBeInTheDocument();
  });

  it('settings show module sections (Types), MCP snippets and About', async () => {
    render(<App />);
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    expect(screen.getByRole('heading', { name: 'Settings', level: 1 })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Types' })).toBeInTheDocument();
    expect(await screen.findByDisplayValue('Bug')).toBeInTheDocument();
    expect(await screen.findByLabelText('Claude Code')).toHaveTextContent(
      "claude mcp add workdesk -- '/opt/Workdesk App/workdesk-mcp' --db '/home/me/My Data/workdesk.db'",
    );
    expect(screen.getByLabelText('Claude Desktop')).toHaveTextContent('"mcpServers"');
    expect(await screen.findByText("Development builds don't update themselves.")).toBeInTheDocument();
  });

  it('warns how many tasks lose a type before deleting it', async () => {
    const { mockApi } = await import('@/test/mockApi');
    render(<App />);
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Delete type Bug' }));
    expect(await screen.findByText('1 task will lose this type.')).toBeInTheDocument();
    expect(mockApi.boardListTasks).toHaveBeenCalledWith({ taskType: 't1' });
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(mockApi.boardDeleteType).toHaveBeenCalledWith('t1');
  });
});
