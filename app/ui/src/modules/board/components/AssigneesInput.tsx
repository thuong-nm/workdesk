import { useState, type KeyboardEvent } from 'react';
import type { Person } from '@/lib/api';
import { S } from '@/lib/strings';
import { Icon } from '@/components/sketch/Icon';
import { Avatar } from '@/components/ui/Marks';
import { Select } from '@/components/ui/Field';
import { useProjects } from '@/stores/projects';
import { peopleOf, useBoard } from '../store';
import { useWithAvatars } from '../hooks/useAvatars';

const same = (a: string, b: string) => a.normalize('NFC').toLocaleLowerCase('vi') === b.normalize('NFC').toLocaleLowerCase('vi');

/**
 * Assignees as chips with their pictures (the control is `#task-assignees`, which the caller labels). Saves the whole
 * list (people by id, new names as typed), replacing it.
 * - On the personal board, typing a name and pressing Enter (or comma, or leaving the field) adds it — an unknown name
 *   creates the person. Backspace in the empty field removes the last chip.
 * - On a project, tasks go to its members only (DECISIONS D123): a list of the members not yet assigned. A former
 *   member keeps the chip they had until someone removes it.
 */
export function AssigneesInput({ projectId, value, onChange }: { projectId: string; value: Person[]; onChange: (people: string[]) => void }) {
  const people = useBoard((s) => peopleOf(s, projectId));
  const project = useProjects((s) => s.projects.some((p) => p.id === projectId && !p.personal));
  const chips = useWithAvatars(projectId, value);
  const [text, setText] = useState('');
  const ids = value.map((p) => p.id);
  const remove = (id: string) => onChange(ids.filter((x) => x !== id));

  const chipList = chips.map((p) => (
    <span key={p.id} className="wd-text-body inline-flex items-center gap-1 rounded-swash border-thin border-line bg-surface py-half pl-half pr-half">
      <Avatar person={p} />
      <span className="pl-half">{p.name}</span>
      <button type="button" className="btn-quiet min-h-6 min-w-6 p-0" aria-label={S.task.removeAssignee(p.name)} onClick={() => remove(p.id)}>
        <Icon name="close" className="size-3" />
      </button>
    </span>
  ));

  if (project) {
    const members = people.filter((p) => p.member && !ids.includes(p.id));
    return (
      <div className="flex flex-col gap-1">
        <div className="flex flex-wrap items-center gap-2">
          {chipList}
          <Select
            id="task-assignees"
            className="min-w-24 flex-1"
            value=""
            disabled={members.length === 0}
            onChange={(e) => e.target.value && onChange([...ids, e.target.value])}
          >
            <option value="">{members.length ? S.task.addMember : S.task.everyMemberAssigned}</option>
            {members.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </Select>
        </div>
        <p className="wd-text-caption text-ink-muted">{S.task.membersOnly}</p>
      </div>
    );
  }

  const names = value.map((p) => p.name);
  const suggestions = people.filter((p) => !names.some((n) => same(n, p.name)));
  const add = (raw: string) => {
    const typed = raw.trim().replace(/,$/, '').trim();
    setText('');
    if (!typed || names.some((n) => same(n, typed))) return;
    // Reuse an existing person when the name matches.
    const known = people.find((p) => same(p.name, typed));
    onChange([...ids, known?.id ?? typed]);
  };
  const onKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter' || e.key === ',') {
      e.preventDefault();
      add(text);
    } else if (e.key === 'Backspace' && !text && ids.length) {
      remove(ids[ids.length - 1]);
    }
  };

  return (
    <div>
      <div className="flex flex-wrap items-center gap-2">
        {chipList}
        <input
          id="task-assignees"
          className="field min-w-24 flex-1"
          list="task-people-suggestions"
          value={text}
          placeholder={S.task.assigneesPlaceholder}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={onKey}
          onBlur={() => text.trim() && add(text)}
        />
        <datalist id="task-people-suggestions">
          {suggestions.map((p) => (
            <option key={p.id} value={p.name} />
          ))}
        </datalist>
      </div>
    </div>
  );
}
