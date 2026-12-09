import { useEffect, useRef, useState, type DragEvent, type ReactNode } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { cn } from '@/lib/cn';
import { draggingFiles } from '@/lib/fileDrop';
import { toast } from '@/stores/toasts';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { formatBytes } from '../lib/text';

/**
 * "Open a file…": the system's file chooser (an `<input type="file">`, which every webview turns into the native
 * dialog). `accept` narrows what it offers ("image/*", ".gz"). The file is read in the UI; nothing is uploaded.
 */
export function OpenFileButton({ onFile, onFiles, accept, label = S.tools.openFile, variant = 'secondary' }: {
  onFile?: (file: File) => void;
  /** Instead of `onFile`: several files may be chosen at once. */
  onFiles?: (files: File[]) => void;
  accept?: string;
  label?: string;
  variant?: 'secondary' | 'quiet';
}) {
  const input = useRef<HTMLInputElement>(null);
  return (
    <>
      <Button variant={variant} className={variant === 'quiet' ? 'wd-text-label px-2' : undefined} onClick={() => input.current?.click()}>
        <Icon name="upload" className="size-4" />
        {label}
      </Button>
      <input
        ref={input}
        type="file"
        accept={accept}
        multiple={onFiles !== undefined}
        hidden
        onChange={(e) => {
          const files = [...(e.target.files ?? [])];
          // The same file chosen twice in a row still counts.
          e.target.value = '';
          if (files.length === 0) return;
          if (onFiles) onFiles(files);
          else onFile?.(files[0]);
        }}
      />
    </>
  );
}

/** The file a tool is working on: its name and size, in a pencil note. */
export function FileInfo({ file }: { file: { name: string; size: number } }) {
  return <span className="wd-text-pencil-note text-ink-muted">{S.tools.fileInfo(file.name, formatBytes(file.size, dateLocale()))}</span>;
}

/** Which files a drop zone opens, and how to name them when it refuses some ("images", ".pem, .crt or .cer files"). */
export interface FileKinds {
  accepts: (file: File) => boolean;
  name: string;
}

export const IMAGE_FILES: FileKinds = {
  // A file without a type (an unknown extension) is tried too: its bytes decide.
  accepts: (file) => file.type.startsWith('image/') || file.type === '',
  get name() {
    return S.tools.imageFiles;
  },
};

/** Keeps what `kinds` opens (the first one, unless `multiple`); a toast names the files it refused. */
function takeFiles(files: File[], kinds: FileKinds, multiple: boolean): File[] {
  const taken = files.filter(kinds.accepts);
  const refused = files.filter((f) => !kinds.accepts(f));
  if (refused.length > 0) toast({ title: S.tools.notAccepted(refused.map((f) => f.name || '?'), kinds.name), variant: 'error' });
  return multiple ? taken : taken.slice(0, 1);
}

/**
 * Where a tool takes files dragged in from the system, around its input. While files are over it, it says "Drop to
 * open". With `paste`, an image pasted anywhere in the tool (Ctrl+V) counts too, unless it is text going into a field.
 * Files the tool doesn't open are named in a toast; nothing is called when none is left.
 */
export function DropZone({ onFiles, kinds, multiple = false, paste = false, className, children }: {
  onFiles: (files: File[]) => void;
  kinds: FileKinds;
  multiple?: boolean;
  paste?: boolean;
  className?: string;
  children: ReactNode;
}) {
  const [over, setOver] = useState(false);
  // dragenter / dragleave fire for every child crossed: count them, so leaving a child doesn't end the hover.
  const depth = useRef(0);
  // The paste listener lives as long as the zone; it reads the props of the latest render.
  const latest = useRef({ onFiles, kinds, multiple });
  useEffect(() => {
    latest.current = { onFiles, kinds, multiple };
  });

  useEffect(() => {
    if (!paste) return;
    const onPaste = (e: ClipboardEvent) => {
      const files = [...(e.clipboardData?.files ?? [])];
      if (files.length === 0) return;
      const field = e.target instanceof Element && e.target.closest('input, textarea, [contenteditable="true"]');
      if (field && e.clipboardData?.types.includes('text/plain')) return;
      e.preventDefault();
      const { onFiles: take, kinds: k, multiple: many } = latest.current;
      const taken = takeFiles(files, k, many);
      if (taken.length > 0) take(taken);
    };
    window.addEventListener('paste', onPaste);
    return () => window.removeEventListener('paste', onPaste);
  }, [paste]);

  const leave = () => {
    depth.current = 0;
    setOver(false);
  };
  const handlers = {
    onDragEnter: (e: DragEvent) => {
      if (!draggingFiles(e)) return;
      e.preventDefault();
      depth.current += 1;
      setOver(true);
    },
    onDragOver: (e: DragEvent) => {
      if (!draggingFiles(e)) return;
      e.preventDefault();
      e.dataTransfer.dropEffect = 'copy';
    },
    onDragLeave: (e: DragEvent) => {
      if (!draggingFiles(e)) return;
      depth.current -= 1;
      if (depth.current <= 0) leave();
    },
    onDrop: (e: DragEvent) => {
      if (!draggingFiles(e)) return;
      e.preventDefault();
      leave();
      const taken = takeFiles([...e.dataTransfer.files], kinds, multiple);
      if (taken.length > 0) onFiles(taken);
    },
  };

  return (
    <div className={cn('relative', className)} {...handlers}>
      {children}
      {over && (
        <div className="pointer-events-none absolute inset-0 z-10 flex items-center justify-center rounded-sketch-2 border border-dashed border-primary bg-surface-sunken">
          <span className="wd-text-label flex items-center gap-2 text-ink">
            <Icon name="upload" className="size-4" />
            {S.tools.dropToOpen}
          </span>
        </div>
      )}
    </div>
  );
}
