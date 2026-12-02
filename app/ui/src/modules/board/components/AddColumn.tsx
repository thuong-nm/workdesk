import { useState } from 'react';
import { S } from '@/lib/strings';
import { TextInput } from '@/components/ui/Field';
import { Icon } from '@/components/sketch/Icon';
import { useBoard } from '../store';

/** "+ Add column" at the end of the row; turns into a name field. */
export function AddColumn() {
  const [editing, setEditing] = useState(false);
  const [name, setName] = useState('');
  const createColumn = useBoard((s) => s.createColumn);
  const commit = () => {
    const v = name.trim();
    if (v) void createColumn(v);
    setName('');
    setEditing(false);
  };
  if (!editing) {
    return (
      <button
        type="button"
        onClick={() => setEditing(true)}
        className="wd-text-label flex h-12 w-column shrink-0 items-center justify-center gap-2 rounded-sketch-3 border border-dashed border-ink-muted text-ink-muted hover:bg-surface-sunken hover:text-ink"
      >
        <Icon name="plus" />
        {S.board.addColumn}
      </button>
    );
  }
  return (
    <div className="w-column shrink-0 rounded-sketch-3 bg-surface-sunken p-3">
      <label htmlFor="new-column-name" className="field-label">
        {S.board.columnName}
      </label>
      <TextInput
        id="new-column-name"
        autoFocus
        value={name}
        onChange={(e) => setName(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === 'Enter') commit();
          if (e.key === 'Escape') {
            e.stopPropagation();
            setName('');
            setEditing(false);
          }
        }}
      />
    </div>
  );
}
