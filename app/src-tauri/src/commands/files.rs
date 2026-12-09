//! Saving what a tool of the Tools module made (a CSV, a converted image, a .gz file…) to the path its save dialog
//! (`@tauri-apps/plugin-dialog`) returned: the webview never writes files (D61). The tools themselves run in the UI
//! (D130); this is the only command they need.

use std::path::{Path, PathBuf};

use percent_encoding::percent_decode_str;
use tauri::ipc::{InvokeBody, Request};

use crate::error::{CmdError, CmdResult};

/// The header that names the file: its path as percent-encoded UTF-8 (`encodeURIComponent`), since a header is ASCII.
const PATH_HEADER: &str = "x-workdesk-path";

/// Writes the request's body, the file's bytes sent raw (not JSON), to the path in the `x-workdesk-path` header,
/// replacing the file. Raw, a file of hundreds of megabytes costs no base64 text on either side, and text is written
/// exactly as the tool encoded it (strings over IPC are normalised to NFC).
#[tauri::command]
pub async fn files_save(request: Request<'_>) -> CmdResult<()> {
    let path = path_from_header(
        request
            .headers()
            .get(PATH_HEADER)
            .and_then(|v| v.to_str().ok()),
    )?;
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(CmdError::new(
            "invalid",
            "The file's contents must be sent as bytes; nothing was written.",
        ));
    };
    save_file(&path, bytes)
}

fn path_from_header(header: Option<&str>) -> CmdResult<PathBuf> {
    header
        .and_then(|v| percent_decode_str(v).decode_utf8().ok())
        .filter(|p| !p.is_empty())
        .map(|p| PathBuf::from(p.as_ref()))
        .ok_or_else(|| {
            CmdError::new(
                "invalid",
                format!("No file to save to: the {PATH_HEADER} header must hold the path chosen in the save dialog."),
            )
        })
}

fn save_file(path: &Path, bytes: &[u8]) -> CmdResult<()> {
    if path.file_name().is_none() || path.is_dir() {
        return Err(CmdError::new(
            "invalid",
            format!(
                "\"{}\" is a folder, not a file. Choose a file name to save to.",
                path.display()
            ),
        ));
    }
    std::fs::write(path, bytes).map_err(|e| {
        CmdError::new(
            "invalid",
            format!(
                "Can't save to \"{}\": {e}. Choose another folder or file name.",
                path.display()
            ),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_bytes_and_replaces_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Bảng kê.csv");
        let text = "tên,số\nHuế,1\n";
        save_file(&path, text.as_bytes()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);

        let bytes = [0x1f_u8, 0x8b, 0x08, 0x00, 0xff];
        save_file(&path, &bytes).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes);

        save_file(&path, &[]).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"");
    }

    #[test]
    fn refuses_folders() {
        let dir = tempfile::tempdir().unwrap();
        let e = save_file(dir.path(), b"hi").unwrap_err();
        assert_eq!(e.code, "invalid");
        assert!(e.message.contains("folder"), "{}", e.message);
    }

    #[test]
    fn reads_the_percent_encoded_path() {
        // encodeURIComponent("/tmp/Bảng kê 100%.csv")
        let path = path_from_header(Some("%2Ftmp%2FB%E1%BA%A3ng%20k%C3%AA%20100%25.csv")).unwrap();
        assert_eq!(path, PathBuf::from("/tmp/Bảng kê 100%.csv"));

        for header in [None, Some(""), Some("%FF%FE")] {
            let e = path_from_header(header).unwrap_err();
            assert_eq!(e.code, "invalid");
            assert!(e.message.contains(PATH_HEADER), "{}", e.message);
        }
    }
}
