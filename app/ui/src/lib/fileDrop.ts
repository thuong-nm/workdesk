// Files dragged in from the system. The window's native drop handling is off (tauri.conf.json → dragDropEnabled), so
// the page gets the files like a browser does, and only a drop zone (a tool's input) takes them. Anywhere else a drop
// must do nothing: a webview's default is to open the file in place of the app.

/** Whether a drag carries files from the system (not text or a link being dragged). */
export const draggingFiles = (e: { dataTransfer: DataTransfer | null }): boolean =>
  e.dataTransfer?.types.includes('Files') ?? false;

/**
 * Refuses dropped files wherever no drop zone took them (a zone calls `preventDefault` first): the pointer shows
 * "can't drop" and the webview does not navigate to the file. Call once at start.
 */
export function guardFileDrops(target: Window = window): void {
  const refuse = (e: DragEvent) => {
    if (e.defaultPrevented || !draggingFiles(e)) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'none';
  };
  target.addEventListener('dragover', refuse);
  target.addEventListener('drop', refuse);
}
