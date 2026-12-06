import type { Project } from '@/lib/api';
import { cn } from '@/lib/cn';
import { initials } from '@/lib/sketch';

type Size = 'sm' | 'md' | 'lg';

const BOX: Record<Size, string> = { sm: 'size-5', md: 'size-6', lg: 'size-10' };
const EMOJI_TEXT: Record<Size, string> = { sm: 'wd-text-body', md: 'wd-text-label', lg: 'wd-text-section-title' };

/** How a project reads in a tooltip: "Website (WEB)", or its name alone. */
export const projectLabel = (p: Pick<Project, 'name' | 'code'>) => (p.code ? `${p.name} (${p.code})` : p.name);

/**
 * A project's icon (DECISIONS D88): its image, else its emoji, else its code (or its name's initials) in a small
 * hand-drawn box. Decorative: whoever shows it says the project's name in words too.
 */
export function ProjectBadge({ project, size = 'sm', className }: { project: Pick<Project, 'name' | 'code' | 'icon'>; size?: Size; className?: string }) {
  const title = projectLabel(project);
  if (project.icon.startsWith('data:image/')) {
    return (
      <img
        src={project.icon}
        alt=""
        title={title}
        draggable={false}
        className={cn(BOX[size], 'shrink-0 rounded-sketch-1 border-thin border-line bg-surface object-cover', className)}
      />
    );
  }
  if (project.icon.startsWith('emoji:')) {
    return (
      <span aria-hidden title={title} className={cn(BOX[size], EMOJI_TEXT[size], 'inline-flex shrink-0 items-center justify-center leading-none', className)}>
        {project.icon.slice('emoji:'.length)}
      </span>
    );
  }
  return (
    <span
      aria-hidden
      title={title}
      className={cn(
        size === 'lg' ? 'wd-text-label h-10 px-2' : 'wd-text-initials h-5 px-1',
        'inline-flex shrink-0 items-center justify-center rounded-sketch-1 border-thin border-line bg-surface text-ink',
        className,
      )}
    >
      {project.code || initials(project.name)}
    </span>
  );
}
