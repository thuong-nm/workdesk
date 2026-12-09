import { useRef } from 'react';
import { S } from '@/lib/strings';
import { dateLocale } from '@/lib/i18n';
import { Button } from '@/components/ui/Button';
import { Icon } from '@/components/sketch/Icon';
import { formatBytes } from '../lib/text';

/**
 * "Open a file…": the system's file chooser (an `<input type="file">`, which every webview turns into the native
 * dialog). `accept` narrows what it offers ("image/*", ".gz"). The file is read in the UI; nothing is uploaded.
 */
export function OpenFileButton({ onFile, accept, label = S.tools.openFile, variant = 'secondary' }: {
  onFile: (file: File) => void;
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
        hidden
        onChange={(e) => {
          const file = e.target.files?.[0];
          // The same file chosen twice in a row still counts.
          e.target.value = '';
          if (file) onFile(file);
        }}
      />
    </>
  );
}

/** The file a tool is working on: its name and size, in a pencil note. */
export function FileInfo({ file }: { file: { name: string; size: number } }) {
  return <span className="wd-text-pencil-note text-ink-muted">{S.tools.fileInfo(file.name, formatBytes(file.size, dateLocale()))}</span>;
}
