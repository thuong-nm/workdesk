import { useEffect, useRef, useState } from 'react';
import type { Column } from '@/lib/api';
import { S } from '@/lib/strings';
import { Popover } from '@/components/ui/Popover';
import { FieldRow, TextInput } from '@/components/ui/Field';
import { Button } from '@/components/ui/Button';
import { Switch } from '@/components/ui/Switch';
import { Icon } from '@/components/sketch/Icon';
import { useBoard } from '../store';
import { limitOf, MAX_COLUMN_LIMIT, MIN_COLUMN_LIMIT, parseColumnLimit } from '../columnLimits';
import { ColorPicker } from './ColorPicker';

/** Column actions: rename, recolour (palette roles), how many cards it draws at first, "Done column", delete. */
export function ColumnMenu({ column, onClose, onDelete }: { column: Column; onClose: () => void; onDelete: () => void }) {
  const [name, setName] = useState(column.name);
  const renameColumn = useBoard((s) => s.renameColumn);
  const setColumnColor = useBoard((s) => s.setColumnColor);
  const setColumnDone = useBoard((s) => s.setColumnDone);
  const commit = () => {
    const v = name.trim();
    if (v && v !== column.name) void renameColumn(column.id, v);
    else setName(column.name);
  };
  return (
    <Popover label={S.board.columnActions(column.name)} onClose={onClose} className="right-0 top-10 w-64">
      <label className="field-label" htmlFor={`col-name-${column.id}`}>
        {S.column.rename}
      </label>
      <TextInput
        id={`col-name-${column.id}`}
        value={name}
        onChange={(e) => setName(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            commit();
            onClose();
          }
        }}
      />
      <p className="field-label mt-3">{S.column.color}</p>
      <ColorPicker value={column.color} onChange={(c) => void setColumnColor(column.id, c)} label={S.column.color} />
      <LimitField columnId={column.id} onDone={onClose} />
      <div className="mt-3 flex items-start justify-between gap-3">
        <div className="min-w-0">
          <p className="field-label">{S.column.done}</p>
          <p className="wd-text-caption text-ink-muted">{S.column.doneHint}</p>
        </div>
        <Switch checked={column.done} label={S.column.done} onChange={(done) => void setColumnDone(column.id, done)} />
      </div>
      <Button variant="danger" size="sm" className="mt-4 w-full" onClick={onDelete}>
        <Icon name="trash" className="size-4" />
        {S.column.delete}
      </Button>
    </Popover>
  );
}

/** Saves a column's "Tasks shown" when `text` is a valid limit (and a new one). False when it is not valid. */
function saveLimit(columnId: string, text: string): boolean {
  const n = parseColumnLimit(text);
  const board = useBoard.getState();
  if (n !== null && n !== limitOf(board.columnLimits, columnId)) board.setColumnLimit(columnId, n);
  return n !== null;
}

/**
 * "Tasks shown": how many cards the column draws before it is scrolled (this computer only). Enter, leaving the field
 * or closing the menu saves a whole number from 1 to 500; anything else is not saved and says why.
 */
function LimitField({ columnId, onDone }: { columnId: string; onDone: () => void }) {
  const limit = useBoard((s) => limitOf(s.columnLimits, columnId));
  const [draft, setDraft] = useState(String(limit));
  const [invalid, setInvalid] = useState(false);
  const typed = useRef(draft);
  const id = `col-limit-${columnId}`;

  // A press outside closes the menu before the field loses focus: a valid number typed there still counts.
  useEffect(() => () => void saveLimit(columnId, typed.current), [columnId]);

  const commit = () => {
    const ok = saveLimit(columnId, draft);
    setInvalid(!ok);
    return ok;
  };
  return (
    <FieldRow
      className="mt-3"
      label={S.column.limit}
      htmlFor={id}
      hint={S.column.limitHint}
      error={invalid ? S.column.limitInvalid(MIN_COLUMN_LIMIT, MAX_COLUMN_LIMIT) : null}
    >
      <TextInput
        id={id}
        type="number"
        inputMode="numeric"
        min={MIN_COLUMN_LIMIT}
        max={MAX_COLUMN_LIMIT}
        step={1}
        value={draft}
        aria-invalid={invalid}
        onChange={(e) => {
          setDraft(e.target.value);
          typed.current = e.target.value;
          setInvalid(false);
        }}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key !== 'Enter') return;
          e.preventDefault();
          if (commit()) onDone();
        }}
      />
    </FieldRow>
  );
}
