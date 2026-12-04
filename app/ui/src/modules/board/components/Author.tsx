import { Avatar } from '@/components/ui/Marks';
import { useBoard } from '../store';
import { useAvatar } from '../hooks/useAvatars';

/**
 * Who wrote an update or moved a task (DECISIONS D106): their name, after their picture when they are a member with
 * one. In the open task's panel (the picture comes from that task's board).
 */
export function Author({ name, person }: { name: string; person: string }) {
  const projectId = useBoard((s) => s.selected?.projectId);
  const avatar = useAvatar(projectId, person);
  return (
    <span className="inline-flex items-center gap-1 align-middle">
      {avatar && <Avatar person={{ name, avatar }} className="size-4" />}
      {name}
    </span>
  );
}
