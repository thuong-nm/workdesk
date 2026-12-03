import { useState, type KeyboardEvent } from 'react';
import type { Person } from '@/lib/api';
import { S } from '@/lib/strings';
import { Icon } from '@/components/sketch/Icon';
import { peopleOf, useBoard } from '../store';

const same = (a: string, b: string) => a.normalize('NFC').toLocaleLowerCase('vi') === b.normalize('NFC').toLocaleLowerCase('vi');

/**
 * Assignees as chips (the input is `#task-assignees`, which the caller labels). Typing a name and pressing Enter (or
 * comma, or leaving the field) adds it — an unknown name creates the person on the task's board. Backspace in the empty
 * field removes the last chip. Saves as a list of names (replaces).
 */
export function AssigneesInput({ projectId, value, onChange }: { projectId: string; value: Person[]; onChange: (names: string[]) => void }) {
  const people = useBoard((s) => peopleOf(s, projectId));
  const [text, setText] = useState('');
  const names = value.map((p) => p.name);
  const suggestions = people.filter((p) => !names.some((n) => same(n, p.name)));

  const add = (raw: string) => {
    const typed = raw.trim().replace(/,$/, '').trim();
    setText('');
    if (!typed || names.some((n) => same(n, typed))) return;
    // Reuse an existing person's spelling when the name matches.
    const known = people.find((p) => same(p.name, typed));
    onChange([...names, known?.name ?? typed]);
  };
  const remove = (name: string) => onChange(names.filter((n) => n !== name));

  const onKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter' || e.key === ',') {
      e.preventDefault();
      add(text);
    } else if (e.key === 'Backspace' && !text && names.length) {
      remove(names[names.length - 1]);
    }
  };

  return (
    <div>
      <div className="flex flex-wrap items-center gap-2">
        {value.map((p) => (
          <span key={p.id} className="wd-text-body inline-flex items-center gap-1 rounded-swash border-thin border-ink bg-surface py-half pl-2 pr-half">
            {p.name}
            <button type="button" className="btn-quiet min-h-6 min-w-6 p-0" aria-label={S.task.removeAssignee(p.name)} onClick={() => remove(p.name)}>
              <Icon name="close" className="size-3" />
            </button>
          </span>
        ))}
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
