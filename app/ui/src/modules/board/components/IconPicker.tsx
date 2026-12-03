import { useRef, useState, type KeyboardEvent } from 'react';
import { cn } from '@/lib/cn';
import { S } from '@/lib/strings';
import { Button } from '@/components/ui/Button';
import { TextInput } from '@/components/ui/Field';
import { Icon } from '@/components/sketch/Icon';
import { ProjectBadge } from './ProjectBadge';

/**
 * The emoji offered for a project's icon, as code points: the design check keeps emoji out of the source (DESIGN.md →
 * Don'ts), and a user's chosen icon is the one exception (DECISIONS D88). All of them show as emoji on their own.
 */
const EMOJI = [
  0x1f680, 0x1f4bb, 0x1f4c8, 0x1f4a1, 0x1f3af, 0x1f525, 0x2b50, 0x1f308, 0x1f3e0, 0x1f4da, 0x1f3a8, 0x1f3b5, 0x1f4e6,
  0x1f4dd, 0x1f4c5, 0x1f9ea, 0x1f41b, 0x1f512, 0x1f310, 0x1f4f1, 0x2615, 0x1f331, 0x1f3c6, 0x1f4b0, 0x1f3ae, 0x1f697,
  0x1f6d2, 0x1f4bc, 0x1f9ed, 0x1f527, 0x1f4e3, 0x1f91d,
].map((cp) => String.fromCodePoint(cp));

/** The side of a stored image icon (pixels); the core takes at most 96 KB. */
const ICON_SIDE = 128;
const MAX_ICON_BYTES = 96 * 1024;

/**
 * An image file as a small square icon: centred, cropped to a square, drawn at 128×128, as a PNG (else WebP or JPEG,
 * whichever fits in 96 KB). Rejects with null when the file can't be read as an image or stays too big.
 */
export async function shrinkImage(file: Blob): Promise<string | null> {
  const url = URL.createObjectURL(file);
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = () => reject(new Error('unreadable'));
      el.src = url;
    });
    const side = Math.min(img.naturalWidth, img.naturalHeight);
    if (!side) return null;
    const canvas = document.createElement('canvas');
    canvas.width = ICON_SIDE;
    canvas.height = ICON_SIDE;
    const ctx = canvas.getContext('2d');
    if (!ctx) return null;
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, 0, 0, ICON_SIDE, ICON_SIDE);
    for (const [type, quality] of [
      ['image/png', undefined],
      ['image/webp', 0.85],
      ['image/jpeg', 0.85],
    ] as const) {
      const data = canvas.toDataURL(type, quality);
      // A browser that can't write that type answers with a PNG: only take what was asked for.
      if (data.startsWith(`data:${type};base64,`) && data.length <= MAX_ICON_BYTES) return data;
    }
    return null;
  } catch {
    return null;
  } finally {
    URL.revokeObjectURL(url);
  }
}

/**
 * A project's icon: a grid of emoji, any other emoji typed or pasted, or an uploaded image (shrunk first); "None"
 * removes it. `onChange` gets the stored form (`emoji:…`, a `data:image/…` URL, or "").
 */
export function IconPicker({
  value,
  project,
  onChange,
  error,
  disabled,
}: {
  value: string;
  /** The project as its badge shows it without an icon (its code or initials). */
  project: { name: string; code: string };
  onChange: (icon: string) => void;
  error?: string | null;
  disabled?: boolean;
}) {
  const [custom, setCustom] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const file = useRef<HTMLInputElement>(null);
  const shown = error ?? problem;

  const pick = (icon: string) => {
    setProblem(null);
    if (icon !== value) onChange(icon);
  };
  const applyCustom = () => {
    const v = custom.trim();
    if (!v) return;
    setCustom('');
    pick(`emoji:${v}`);
  };
  const onCustomKey = (e: KeyboardEvent<HTMLInputElement>) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      applyCustom();
    }
  };
  const upload = async (f: File | undefined) => {
    if (!f) return;
    const data = await shrinkImage(f);
    if (!data) setProblem(S.projects.iconUnreadable);
    else pick(data);
  };

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center gap-3">
        <ProjectBadge project={{ ...project, icon: value }} size="lg" />
        <Button size="sm" disabled={disabled} onClick={() => file.current?.click()}>
          <Icon name="upload" className="size-4" />
          {S.projects.iconUpload}
        </Button>
        <Button size="sm" variant="quiet" disabled={disabled || !value} onClick={() => pick('')}>
          {S.projects.iconRemove}
        </Button>
        <input
          ref={file}
          type="file"
          accept="image/png,image/jpeg,image/webp,image/gif,image/svg+xml"
          className="sr-only"
          tabIndex={-1}
          aria-hidden
          onChange={(e) => {
            void upload(e.target.files?.[0]);
            e.target.value = '';
          }}
        />
      </div>
      <div role="group" aria-label={S.projects.icon} className="flex flex-wrap gap-1">
        {EMOJI.map((emoji) => {
          const on = value === `emoji:${emoji}`;
          return (
            <button
              key={emoji}
              type="button"
              disabled={disabled}
              aria-label={S.projects.iconPick(emoji)}
              aria-pressed={on}
              onClick={() => pick(`emoji:${emoji}`)}
              className={cn(
                'wd-text-label inline-flex size-8 items-center justify-center rounded-sketch-1 leading-none hover:bg-surface-sunken',
                on && 'border-thin border-ink bg-highlight-yellow',
              )}
            >
              {emoji}
            </button>
          );
        })}
      </div>
      <div className="flex items-end gap-2">
        <TextInput
          aria-label={S.projects.iconCustom}
          placeholder={S.projects.iconCustom}
          value={custom}
          maxLength={16}
          disabled={disabled}
          onChange={(e) => setCustom(e.target.value)}
          onKeyDown={onCustomKey}
          onBlur={applyCustom}
        />
      </div>
      {shown && (
        <p role="alert" className="wd-text-caption text-danger">
          {shown}
        </p>
      )}
    </div>
  );
}
