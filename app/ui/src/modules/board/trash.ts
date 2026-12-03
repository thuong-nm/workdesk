// The board's part of the unified Trash view (src/trash/): the trashed tasks of every board — the personal one and
// each project — with restore / delete forever on the board they are in (docs/ipc.md → Trash).
import { api, type TrashedTask } from '@/lib/api';
import { S } from '@/lib/strings';
import { currentProject, useProjects } from '@/stores/projects';
import type { TrashItem, TrashSource } from '../types';
import { useBoard } from './store';

const SOURCE = 'board';

function toItem({ task, board, trashedAt }: TrashedTask): TrashItem {
  return {
    id: task.id,
    source: SOURCE,
    title: task.title,
    body: task.description,
    origin: board.personal ? S.projects.personal : board.name,
    trashedAt,
    // Projects are shared boards: deleting one of their tasks for good deletes it for every member.
    shared: !board.personal,
    ref: board.id,
  };
}

/** The app's own writes send no event: the board on screen reloads itself when the task came back to it. */
function reloadIfShown(boardId: string | undefined) {
  const current = currentProject(useProjects.getState());
  const board = useBoard.getState();
  if (board.status === 'ready' && (!boardId || !current || current.id === boardId)) void board.reload();
}

export const boardTrash: TrashSource = {
  id: SOURCE,
  get label() {
    return S.board.title;
  },
  icon: 'board',
  list: async () => (await api.boardListTrashAll()).map(toItem),
  restore: async (item) => {
    await api.boardRestoreTask(item.id, item.ref);
    reloadIfShown(item.ref);
  },
  purge: async (item) => {
    await api.boardPurgeTask(item.id, item.ref);
  },
  // A board whose whole trash is asked for is emptied in one call; on the others only the asked tasks go, one by one.
  emptyAll: async (items) => {
    const wanted = new Set(items.map((i) => i.id));
    const inTrash = new Map<string, string[]>();
    for (const { task, board } of await api.boardListTrashAll()) inTrash.set(board.id, [...(inTrash.get(board.id) ?? []), task.id]);
    let removed = 0;
    for (const [boardId, ids] of inTrash) {
      const asked = ids.filter((id) => wanted.has(id));
      if (asked.length === 0) continue;
      if (asked.length === ids.length) {
        removed += await api.boardEmptyTrash(boardId);
        continue;
      }
      for (const id of asked) {
        await api.boardPurgeTask(id, boardId);
        removed++;
      }
    }
    return removed;
  },
};
