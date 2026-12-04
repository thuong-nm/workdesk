//! Drawings module commands — one-line wrappers over `workdesk_core::drawings` (contract: docs/ipc.md). They are
//! `async` so Tauri runs them off the main (UI) thread. Export writes the SVG or PNG the UI rendered (it lays the
//! drawing out, D109) to the path its save dialog (`@tauri-apps/plugin-dialog`) returned: the webview never writes
//! files (D61).

use std::borrow::Cow;
use std::path::Path;

use base64::Engine as _;
use tauri::State;
use workdesk_core::drawings::{
    self, AppliedChanges, Drawing, DrawingContent, DrawingFilter, DrawingPatch, ElementChanges,
    NewDrawing,
};

use crate::error::{CmdError, CmdResult};
use crate::state::AppState;

#[tauri::command]
pub async fn drawings_list(
    state: State<'_, AppState>,
    filter: Option<DrawingFilter>,
) -> CmdResult<Vec<Drawing>> {
    state.with(|s| drawings::list_drawings(s, &filter.unwrap_or_default()))
}

#[tauri::command]
pub async fn drawings_get(
    state: State<'_, AppState>,
    drawing: String,
) -> CmdResult<DrawingContent> {
    state.with(|s| drawings::get_drawing(s, &drawing))
}

/// What the editor calls when it shows a drawing: also purges the elements erased more than 7 days ago (D107).
#[tauri::command]
pub async fn drawings_open(
    state: State<'_, AppState>,
    drawing: String,
) -> CmdResult<DrawingContent> {
    state.with(|s| drawings::open_drawing(s, &drawing))
}

#[tauri::command]
pub async fn drawings_create(state: State<'_, AppState>, input: NewDrawing) -> CmdResult<Drawing> {
    state.with(|s| drawings::create_drawing(s, input))
}

#[tauri::command]
pub async fn drawings_update(
    state: State<'_, AppState>,
    drawing: String,
    patch: DrawingPatch,
) -> CmdResult<Drawing> {
    state.with(|s| drawings::update_drawing(s, &drawing, patch))
}

#[tauri::command]
pub async fn drawings_delete(state: State<'_, AppState>, drawing: String) -> CmdResult<Drawing> {
    state.with(|s| drawings::delete_drawing(s, &drawing))
}

#[tauri::command]
pub async fn drawings_restore(state: State<'_, AppState>, drawing: String) -> CmdResult<Drawing> {
    state.with(|s| drawings::restore_drawing(s, &drawing))
}

#[tauri::command]
pub async fn drawings_purge(state: State<'_, AppState>, drawing: String) -> CmdResult<()> {
    state.with(|s| drawings::purge_drawing(s, &drawing))
}

#[tauri::command]
pub async fn drawings_list_trash(state: State<'_, AppState>) -> CmdResult<Vec<Drawing>> {
    state.with(|s| drawings::list_drawing_trash(s))
}

#[tauri::command]
pub async fn drawings_empty_trash(state: State<'_, AppState>) -> CmdResult<usize> {
    state.with(drawings::empty_drawing_trash)
}

/// One change to a drawing's elements (one undo step), all or nothing.
#[tauri::command]
pub async fn drawings_apply(
    state: State<'_, AppState>,
    drawing: String,
    changes: ElementChanges,
) -> CmdResult<AppliedChanges> {
    state.with(|s| drawings::apply_elements(s, &drawing, changes))
}

/// Writes an exported drawing to `path`, replacing the file: the save dialog already asked.
#[tauri::command]
pub async fn drawings_export(path: String, data: String, encoding: String) -> CmdResult<()> {
    export_file(Path::new(&path), &data, &encoding)
}

/// The first bytes of every PNG file.
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

/// `data` is SVG text (`encoding` "utf8") for a `.svg` path, or a PNG in base64 (`encoding` "base64") for a `.png`
/// path; the `data:image/png;base64,` prefix of `canvas.toDataURL()` may stay on. Anything else is refused before the
/// file is touched, so a wrong call never leaves a broken image behind.
fn export_file(path: &Path, data: &str, encoding: &str) -> CmdResult<()> {
    let invalid = |message: String| CmdError::new("invalid", message);
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let bytes: Cow<'_, [u8]> = match (extension.as_deref(), encoding) {
        (Some("svg"), "utf8") => Cow::Borrowed(data.as_bytes()),
        (Some("png"), "base64") => {
            let data = data.trim();
            let data = data.strip_prefix("data:image/png;base64,").unwrap_or(data);
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|_| {
                    invalid("The PNG image could not be read (its data is not base64).".into())
                })?;
            if !bytes.starts_with(PNG_SIGNATURE) {
                return Err(invalid(
                    "The image to save is not a PNG; nothing was written.".into(),
                ));
            }
            Cow::Owned(bytes)
        }
        (Some("svg" | "png"), _) => {
            return Err(invalid(format!(
                "\"{encoding}\" is not how a .{} file is sent: an SVG is \"utf8\" text and a PNG is \"base64\".",
                extension.as_deref().unwrap_or_default()
            )))
        }
        _ => {
            return Err(invalid(format!(
                "A drawing is exported as an .svg or .png file, not \"{}\". Choose a file name ending in .svg or .png.",
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string())
            )))
        }
    };
    std::fs::write(path, bytes).map_err(|e| {
        invalid(format!(
            "Can't save the drawing to \"{}\": {e}. Choose another folder or file name.",
            path.display()
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The smallest valid PNG header, base64: the signature and a few bytes after it.
    fn png_base64() -> (Vec<u8>, String) {
        let mut bytes = PNG_SIGNATURE.to_vec();
        bytes.extend_from_slice(b"\0\0\0\rIHDR");
        let text = base64::engine::general_purpose::STANDARD.encode(&bytes);
        (bytes, text)
    }

    #[test]
    fn writes_svg_text_and_decoded_png_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let svg = dir.path().join("Sơ đồ.SVG");
        let text = "<svg xmlns=\"http://www.w3.org/2000/svg\"><text>Huế</text></svg>";
        export_file(&svg, text, "utf8").unwrap();
        assert_eq!(std::fs::read_to_string(&svg).unwrap(), text);

        let png = dir.path().join("diagram.png");
        let (bytes, data) = png_base64();
        export_file(&png, &data, "base64").unwrap();
        assert_eq!(std::fs::read(&png).unwrap(), bytes);
        // Saving again replaces the file; a data URL (`canvas.toDataURL()`) works as it is.
        std::fs::write(&png, b"old").unwrap();
        export_file(&png, &format!("data:image/png;base64,{data}"), "base64").unwrap();
        assert_eq!(std::fs::read(&png).unwrap(), bytes);
    }

    #[test]
    fn refuses_other_files_and_mismatched_data() {
        let dir = tempfile::tempdir().unwrap();
        let (_, png) = png_base64();
        for (name, data, encoding) in [
            ("diagram.jpg", png.as_str(), "base64"),
            ("diagram", "<svg/>", "utf8"),
            ("diagram.png", "<svg/>", "utf8"),
            ("diagram.svg", png.as_str(), "base64"),
            ("diagram.svg", "<svg/>", "latin1"),
            ("diagram.png", "not base64!", "base64"),
            ("diagram.png", "aGVsbG8=", "base64"),
        ] {
            let path = dir.path().join(name);
            let e = export_file(&path, data, encoding).unwrap_err();
            assert_eq!(e.code, "invalid", "{name} / {encoding}: {}", e.message);
            assert!(!path.exists(), "{name} must not be written");
        }
        let e = export_file(&dir.path().join("notes.md"), "<svg/>", "utf8").unwrap_err();
        assert!(e.message.contains("\"notes.md\""), "{}", e.message);
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing").join("diagram.svg");
        let e = export_file(&path, "<svg/>", "utf8").unwrap_err();
        assert_eq!(e.code, "invalid");
        assert!(
            e.message.starts_with("Can't save the drawing"),
            "{}",
            e.message
        );
    }
}
