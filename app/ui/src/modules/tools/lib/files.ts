// Copying, pasting, opening and saving for the tools. Saving goes through the save dialog and `files_save` (the
// webview never writes files, D61); nothing a tool shows is written anywhere else (D130).
import { api, errorMessage, type FileFilter } from '@/lib/api';
import { S } from '@/lib/strings';
import { toast } from '@/stores/toasts';
import { bytesToBase64, utf8Encode } from './bytes';

/** Copies `text`; says so in a toast when the system refuses. Resolves with whether it worked. */
export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    toast({ title: S.common.copyFailed, description: S.common.copyFailedDetail, variant: 'error' });
    return false;
  }
}

/** The clipboard's text, or `null` (with a toast saying to paste by hand) when it can't be read. */
export async function pasteText(): Promise<string | null> {
  try {
    return await navigator.clipboard.readText();
  } catch {
    toast({ title: S.tools.pasteFailed, description: S.tools.pasteFailedDetail, variant: 'error' });
    return null;
  }
}

/**
 * Asks where to save, then writes `content` (text is written as UTF-8, exactly). Resolves with whether a file was
 * written; a cancelled dialog is not an error. In the browser preview there are no files: a toast says so.
 */
export async function saveFile(defaultName: string, content: string | Uint8Array, filters: FileFilter[]): Promise<boolean> {
  if (!api.canPickFiles()) {
    toast({ title: S.tools.saveFailed, description: S.tools.desktopOnly, variant: 'error' });
    return false;
  }
  try {
    const path = await api.pickToolSavePath(defaultName, filters);
    if (!path) return false;
    const bytes = typeof content === 'string' ? utf8Encode(content) : content;
    await api.filesSave(path, bytesToBase64(bytes));
    toast({ title: S.tools.saved(path.split(/[\\/]/).pop() ?? path) });
    return true;
  } catch (e) {
    toast({ title: S.tools.saveFailed, description: errorMessage(e), variant: 'error' });
    return false;
  }
}

/** A file's contents as text (UTF-8) or bytes. */
export const readFileText = (file: Blob): Promise<string> => file.text();
export const readFileBytes = async (file: Blob): Promise<Uint8Array> => new Uint8Array(await file.arrayBuffer());
