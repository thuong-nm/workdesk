import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, within } from '@testing-library/react';
import type { Activity, ActivityQuery } from '@/lib/api';

vi.mock('@/lib/api', async (orig) => ({ ...(await orig<typeof import('@/lib/api')>()), api: (await import('@/test/mockApi')).mockApi }));

const { mockApi, resetMockApi } = await import('@/test/mockApi');
const { useReport } = await import('./store');
const { useApp } = await import('@/stores/app');
const { App } = await import('@/App');

const at = (h: number) => new Date(new Date().getFullYear(), new Date().getMonth(), new Date().getDate(), h).getTime();
const report = (q: ActivityQuery): Activity => ({
  from: q.from,
  to: q.to,
  me: '',
  authors: ['', 'Claude'],
  unattributedHidden: q.author ? 1 : 0,
  summary: { tasks: 1, done: 1, created: 1, updates: 0, moves: 1 },
  boards: [
    {
      projectId: 'w-me',
      name: 'Personal',
      code: '',
      tasks: [
        {
          id: 't1',
          code: '#00001',
          title: 'Answer the client',
          columnName: 'Done',
          columnColor: 'green',
          columnDone: true,
          typeName: null,
          typeColor: null,
          deleted: false,
          events: [
            { kind: 'created', at: at(7), author: 'Claude' },
            { kind: 'moved', at: at(9), author: '', from: 'Pending', to: 'Done', done: true },
          ],
        },
      ],
    },
  ],
});

beforeEach(() => {
  resetMockApi();
  useReport.getState().resetForProfile();
  useApp.setState(useApp.getInitialState(), true);
  mockApi.reportActivity.mockImplementation(async (q) => report(q));
});

async function openReport() {
  render(<App />);
  fireEvent.click(within(screen.getByRole('navigation', { name: 'Modules' })).getByRole('button', { name: 'Report' }));
  await screen.findByText('Answer the client');
}

describe('report view', () => {
  it('shows today on every board, with who else did something', async () => {
    await openReport();
    const q = mockApi.reportActivity.mock.calls.at(-1)![0];
    expect(q.to - q.from).toBeGreaterThanOrEqual(23 * 3_600_000);
    expect(new Date(q.from).getHours()).toBe(0);
    expect(screen.getByText(/^Today, /)).toBeTruthy();
    expect(screen.getByText('1 task · 1 done · 1 new · 1 move')).toBeTruthy();
    expect(screen.getByText('by Claude')).toBeTruthy();
    expect(screen.getByText('Pending → Done')).toBeTruthy();
  });

  it('asks again for the author picked, and for the week', async () => {
    await openReport();
    const authors = screen.getByRole('group', { name: 'Show what was done by' });
    fireEvent.click(within(authors).getByRole('button', { name: 'Claude' }));
    await screen.findByText(/with no known author/);
    expect(mockApi.reportActivity.mock.calls.at(-1)![0].author).toBe('Claude');
    fireEvent.click(within(screen.getByRole('group', { name: 'Report period' })).getByRole('button', { name: 'Week' }));
    await screen.findByRole('group', { name: 'Group by' });
    const q = mockApi.reportActivity.mock.calls.at(-1)![0];
    expect(new Date(q.from).getDay()).toBe(1); // a Monday
    expect(Math.round((q.to - q.from) / 86_400_000)).toBe(7);
  });

  it('loads again when the profile switches while it is open', async () => {
    await openReport();
    const before = mockApi.reportActivity.mock.calls.length;
    act(() => useReport.getState().resetForProfile());
    await screen.findByText('Answer the client');
    expect(mockApi.reportActivity.mock.calls.length).toBe(before + 1);
  });
});
