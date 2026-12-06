import type { Color, Person } from '@/lib/api';
import { cn } from '@/lib/cn';
import { ROLE_DOT, ROLE_MARK, initials } from '@/lib/sketch';

/** Status dot: role fill + 1.5px ink outline, hand-drawn circle. */
export function StatusDot({ color, className }: { color: Color; className?: string }) {
  return <span aria-hidden className={cn('inline-block size-3 shrink-0 rounded-blob border-thin border-ink', ROLE_DOT[color], className)} />;
}

/** Handwritten label on a highlighter swash (task type). */
export function TypeBadge({ name, color, className }: { name: string; color: Color; className?: string }) {
  return (
    <span className={cn('wd-text-badge inline-block max-w-full truncate rounded-swash px-1h py-half text-on-highlight', ROLE_MARK[color], className)}>
      {name}
    </span>
  );
}

/**
 * A person's picture (a member's account picture, DESIGN.md → Avatar) or, without one, their initials, in a hand-drawn
 * circle. The picture is the person's own content, so it is shown as it is.
 */
export function Avatar({ person, className }: { person: Pick<Person, 'name' | 'avatar'>; className?: string }) {
  return (
    <span
      title={person.name}
      className={cn(
        'wd-text-initials inline-flex size-avatar shrink-0 items-center justify-center overflow-hidden rounded-blob border-thin border-line bg-surface text-ink',
        className,
      )}
    >
      {person.avatar ? <img src={person.avatar} alt="" className="size-full object-cover" draggable={false} /> : initials(person.name)}
    </span>
  );
}

/** Up to `max` avatars, then "+n". */
export function AvatarStack({ people, max = 3 }: { people: Person[]; max?: number }) {
  if (people.length === 0) return null;
  const shown = people.slice(0, max);
  const rest = people.length - shown.length;
  return (
    <span className="flex shrink-0 items-center -space-x-1" aria-label={people.map((p) => p.name).join(', ')} role="img">
      {shown.map((p) => (
        <Avatar key={p.id} person={p} />
      ))}
      {rest > 0 && (
        <span className="wd-text-initials inline-flex size-avatar items-center justify-center rounded-blob border-thin border-line bg-surface-sunken text-ink">
          +{rest}
        </span>
      )}
    </span>
  );
}
