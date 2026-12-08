import { AiMark } from '@/components/ui/AiMark';
import { Avatar } from '@/components/ui/Marks';
import { useBoard } from '../store';
import { useAvatar } from '../hooks/useAvatars';

/**
 * Who wrote an update or moved a task (DECISIONS D122): their name, after their picture when they are a member with
 * one, or after the app's mark when an AI app did it (D129). In the open task's panel (the picture comes from that
 * task's board).
 */
export function Author({ name, person }: { name: string; person: string }) {
  const projectId = useBoard((s) => s.selected?.projectId);
  const avatar = useAvatar(projectId, person);
  return (
    <span className="inline-flex items-center gap-1 align-middle">
      {avatar && <Avatar person={{ name, avatar }} className="size-4" />}
      <AiMark name={name} person={person} />
      {name}
    </span>
  );
}
