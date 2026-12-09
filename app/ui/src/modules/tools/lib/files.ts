// Copying, pasting, opening and saving for the tools. Saving goes through the save dialog and `files_save` (the
// webview never writes files, D61); nothing a tool shows is written anywhere else (D130).
import { api, errorMessage, type FileFilter } from '@/lib/api';
import { S } from '@/lib/strings';
import { toast } from '@/stores/toasts';
import { utf8Encode } from './bytes';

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
export async function saveFile(defaultName: string, content: string | Uint8Array | Blob, filters: FileFilter[]): Promise<boolean> {
  if (!api.canPickFiles()) {
    toast({ title: S.tools.saveFailed, description: S.tools.desktopOnly, variant: 'error' });
    return false;
  }
  try {
    const path = await api.pickToolSavePath(defaultName, filters);
    if (!path) return false;
    await api.filesSave(path, await toBytes(content));
    toast({ title: S.tools.saved(path.split(/[\\/]/).pop() ?? path) });
    return true;
  } catch (e) {
    toast({ title: S.tools.saveFailed, description: errorMessage(e), variant: 'error' });
    return false;
  }
}

/** A file a tool made, to be saved with others. */
export interface MadeFile {
  name: string;
  data: Uint8Array | Blob;
}

/**
 * Asks for a folder, then writes each file into it as a new file, never replacing one (a taken name becomes
 * "name (2).ext"). Resolves with how many were written; a cancelled dialog writes none. A toast says where they went,
 * or how many failed and why.
 */
export async function saveFilesToFolder(files: readonly MadeFile[]): Promise<number> {
  if (!api.canPickFiles()) {
    toast({ title: S.tools.saveFailed, description: S.tools.desktopOnly, variant: 'error' });
    return 0;
  }
  let folder: string | null;
  try {
    folder = await api.pickFolder();
  } catch (e) {
    toast({ title: S.tools.saveFailed, description: errorMessage(e), variant: 'error' });
    return 0;
  }
  if (!folder) return 0;
  let saved = 0;
  let failure: unknown = null;
  for (const file of files) {
    try {
      await api.filesSaveToFolder(folder, safeFileName(file.name), await toBytes(file.data));
      saved += 1;
    } catch (e) {
      failure ??= e;
    }
  }
  const folderName = folder.split(/[\\/]/).filter(Boolean).pop() ?? folder;
  if (failure === null) toast({ title: S.tools.savedMany(saved, folderName) });
  else toast({ title: S.tools.savedSome(saved, files.length), description: errorMessage(failure), variant: 'error' });
  return saved;
}

/** `name` as a file name any system takes: no slashes or characters Windows refuses, no trailing dot; never empty. */
export function safeFileName(name: string): string {
  // eslint-disable-next-line no-control-regex
  const cleaned = name.replace(/[\u0000-\u001f<>:"/\\|?*]/g, '_').replace(/[. ]+$/, '').trim();
  return cleaned === '' ? 'file' : cleaned;
}

const toBytes = async (content: string | Uint8Array | Blob): Promise<Uint8Array> =>
  typeof content === 'string' ? utf8Encode(content) : content instanceof Uint8Array ? content : new Uint8Array(await content.arrayBuffer());

/** A file's contents as text (UTF-8) or bytes. */
export const readFileText = (file: Blob): Promise<string> => file.text();
export const readFileBytes = async (file: Blob): Promise<Uint8Array> => new Uint8Array(await file.arrayBuffer());
