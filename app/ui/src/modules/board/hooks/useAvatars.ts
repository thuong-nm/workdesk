import { useMemo } from 'react';
import type { Person } from '@/lib/api';
import { peopleOf, useBoard } from '../store';

/**
 * `persons` (a task's assignees, an update's author…) with their pictures, looked up among the people of the task's
 * board: assignees carry no picture, the board's people list does (DECISIONS D121).
 */
export function useWithAvatars<P extends Pick<Person, 'id'>>(projectId: string | undefined, persons: P[]): (P & { avatar?: string })[] {
  const people = useBoard((s) => peopleOf(s, projectId));
  return useMemo(
    () =>
      persons.map((p) => {
        const avatar = people.find((q) => q.id === p.id)?.avatar;
        return avatar ? { ...p, avatar } : p;
      }),
    [people, persons],
  );
}

/** The picture of the person `personId` of the task's board, if any. */
export function useAvatar(projectId: string | undefined, personId: string): string | undefined {
  return useBoard((s) => (personId ? peopleOf(s, projectId).find((p) => p.id === personId)?.avatar : undefined));
}
