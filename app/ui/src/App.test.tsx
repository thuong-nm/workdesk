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

  it('settings are split into tabs: Account first, then Appearance, Background & notifications, Board (Types), MCP and About', async () => {
    render(<App />);
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    expect(screen.getByRole('heading', { name: 'Settings', level: 1 })).toBeInTheDocument();
    const tablist = screen.getByRole('tablist', { name: 'Settings sections' });
    const tabs = within(tablist).getAllByRole('tab');
    expect(tabs.map((t) => t.textContent)).toEqual(['Account', 'Appearance', 'Background & notifications', 'Board', 'MCP', 'About']);
    expect(tabs[0]).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByRole('tabpanel', { name: 'Account' })).toBeInTheDocument();
    expect(await screen.findByRole('button', { name: 'Sign in with Google' })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'Types' })).toBeNull();

    fireEvent.click(within(tablist).getByRole('tab', { name: 'Board' }));
    expect(screen.getByRole('tabpanel', { name: 'Board' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Types' })).toBeInTheDocument();
    expect(await screen.findByDisplayValue('Bug')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Sign in with Google' })).toBeNull();

    fireEvent.click(within(tablist).getByRole('tab', { name: 'MCP' }));
    expect(screen.getByRole('heading', { name: 'MCP server' })).toBeInTheDocument();
    expect(await screen.findByLabelText('Claude Code')).toHaveTextContent(
      "claude mcp add workdesk -- '/opt/Workdesk App/workdesk-mcp' --db '/home/me/My Data/workdesk.db'",
    );
    expect(screen.getByLabelText('Claude Desktop')).toHaveTextContent('"mcpServers"');
    expect(screen.getByLabelText('Grok Build (Cursor)')).toHaveTextContent('"mcpServers"');
    expect(screen.getByLabelText('VS Code')).toHaveTextContent('"servers"');
    expect(screen.getByLabelText('Command')).toHaveTextContent('/opt/Workdesk App/workdesk-mcp');

    fireEvent.click(within(tablist).getByRole('tab', { name: 'About' }));
    expect(await screen.findByText("Development builds don't update themselves.")).toBeInTheDocument();
  });

  it('moves between settings tabs with the arrow keys and keeps the tab while you visit the board', async () => {
    render(<App />);
    const nav = screen.getByRole('navigation', { name: 'Modules' });
    fireEvent.click(within(nav).getByRole('button', { name: 'Settings' }));
    const account = screen.getByRole('tab', { name: 'Account' });
    expect(account).toHaveAttribute('tabindex', '0');
    expect(screen.getByRole('tab', { name: 'About' })).toHaveAttribute('tabindex', '-1');

    account.focus();
    fireEvent.keyDown(account, { key: 'ArrowRight' });
    const appearance = screen.getByRole('tab', { name: 'Appearance' });
    expect(appearance).toHaveFocus();
    expect(appearance).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByRole('radiogroup', { name: 'Theme' })).toBeInTheDocument();

    fireEvent.keyDown(appearance, { key: 'ArrowLeft' });
    fireEvent.keyDown(screen.getByRole('tab', { name: 'Account' }), { key: 'ArrowLeft' });
    expect(screen.getByRole('tab', { name: 'About' })).toHaveFocus();
    fireEvent.keyDown(screen.getByRole('tab', { name: 'About' }), { key: 'Home' });
    expect(screen.getByRole('tab', { name: 'Account' })).toHaveFocus();
    fireEvent.keyDown(screen.getByRole('tab', { name: 'Account' }), { key: 'End' });
    expect(screen.getByRole('tab', { name: 'About' })).toHaveAttribute('aria-selected', 'true');

    fireEvent.click(within(nav).getByRole('button', { name: 'Board' }));
    expect(screen.queryByRole('tablist')).toBeNull();
    fireEvent.click(within(nav).getByRole('button', { name: 'Settings' }));
    expect(screen.getByRole('tab', { name: 'About' })).toHaveAttribute('aria-selected', 'true');
  });

  it('warns how many tasks lose a type before deleting it', async () => {
    const { mockApi } = await import('@/test/mockApi');
    render(<App />);
    fireEvent.click(screen.getByRole('button', { name: 'Settings' }));
    fireEvent.click(screen.getByRole('tab', { name: 'Board' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Delete type Bug' }));
    expect(await screen.findByText('1 task will lose this type.')).toBeInTheDocument();
    expect(mockApi.boardListTasks).toHaveBeenCalledWith({ taskType: 't1' });
    fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(mockApi.boardDeleteType).toHaveBeenCalledWith('t1');
  });
});
