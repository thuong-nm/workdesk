import { useState } from 'react';
import type { Column } from '@/lib/api';
import { S } from '@/lib/strings';
import { Popover } from '@/components/ui/Popover';
import { TextInput } from '@/components/ui/Field';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { useBoard } from '../store';
import { ColorPicker } from './ColorPicker';

/** Column actions: rename, recolour (palette roles), delete. */
export function ColumnMenu({ column, onClose, onDelete }: { column: Column; onClose: () => void; onDelete: () => void }) {
  const [name, setName] = useState(column.name);
  const renameColumn = useBoard((s) => s.renameColumn);
  const setColumnColor = useBoard((s) => s.setColumnColor);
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
      <Button variant="danger" size="sm" className="mt-4 w-full" onClick={onDelete}>
        <Icon name="trash" className="size-4" />
        {S.column.delete}
      </Button>
    </Popover>
  );
}
