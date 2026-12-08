//! Saving what a tool of the Tools module made (a CSV, a converted image, a .gz file…) to the path its save dialog
//! (`@tauri-apps/plugin-dialog`) returned: the webview never writes files (D61). The tools themselves run in the UI
//! (D130); this is the only command they need.

use std::path::Path;

use base64::Engine as _;

use crate::error::{CmdError, CmdResult};

/// Writes `data` (the file's bytes in standard base64) to `path`, replacing the file. Text is sent as base64 of its
/// UTF-8 bytes too, so it is written exactly as the tool made it (strings over IPC are normalised to NFC).
#[tauri::command]
pub async fn files_save(path: String, data: String) -> CmdResult<()> {
    save_file(Path::new(&path), &data)
}

fn save_file(path: &Path, data: &str) -> CmdResult<()> {
    let invalid = |message: String| CmdError::new("invalid", message);
    if path.file_name().is_none() || path.is_dir() {
        return Err(invalid(format!(
            "\"{}\" is a folder, not a file. Choose a file name to save to.",
            path.display()
        )));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .map_err(|_| {
            invalid(
                "The file's contents could not be read (they are not base64); nothing was written."
                    .into(),
            )
        })?;
    std::fs::write(path, bytes).map_err(|e| {
        invalid(format!(
            "Can't save to \"{}\": {e}. Choose another folder or file name.",
            path.display()
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_decoded_bytes_and_replaces_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Bảng kê.csv");
        let text = "tên,số\nHuế,1\n";
        let data = base64::engine::general_purpose::STANDARD.encode(text);
        save_file(&path, &data).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);

        let bytes = [0x1f_u8, 0x8b, 0x08, 0x00, 0xff];
        save_file(
            &path,
            &base64::engine::general_purpose::STANDARD.encode(bytes),
        )
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }

    #[test]
    fn refuses_folders_and_data_that_is_not_base64() {
        let dir = tempfile::tempdir().unwrap();
        let e = save_file(dir.path(), "aGk=").unwrap_err();
        assert_eq!(e.code, "invalid");
        assert!(e.message.contains("folder"), "{}", e.message);

        let path = dir.path().join("out.txt");
        let e = save_file(&path, "not base64!").unwrap_err();
        assert_eq!(e.code, "invalid");
        assert!(!path.exists(), "nothing must be written");
    }
}
