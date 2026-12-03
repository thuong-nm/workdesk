import { cn } from '@/lib/cn';

/** One entry of a module's view switch (Board / Trash, Notes / Trash): `label` text, the active one on a swash. */
export function ViewTab({ active, onClick, children }: { active: boolean; onClick: () => void; children: string }) {
  return (
    <button type="button" aria-pressed={active} onClick={onClick} className={cn('wd-text-label px-2 py-1', active ? 'text-ink' : 'text-ink-muted hover:text-ink')}>
      <span className={cn('rounded-swash px-1', active && 'bg-highlight-yellow text-on-highlight')}>{children}</span>
    </button>
  );
}
