//! Saving what a tool of the Tools module made (a CSV, a converted image, a .gz file…) to the path its save dialog
//! (`@tauri-apps/plugin-dialog`) returned: the webview never writes files (D61). The tools themselves run in the UI
//! (D130); these are the only commands they need: one file to the path the save dialog gave, or several new files
//! into the folder the open dialog gave.

use std::io::Write;
use std::path::{Path, PathBuf};

use percent_encoding::percent_decode_str;
use tauri::ipc::{InvokeBody, Request};

use crate::error::{CmdError, CmdResult};

/// The header that names the file: its path as percent-encoded UTF-8 (`encodeURIComponent`), since a header is ASCII.
const PATH_HEADER: &str = "x-workdesk-path";
/// The folder for `files_save_to_folder`, encoded the same way.
const FOLDER_HEADER: &str = "x-workdesk-folder";
/// The file's name in that folder, encoded the same way.
const NAME_HEADER: &str = "x-workdesk-name";
/// How many numbered names (`photo (2).png` … ) are tried before giving up on a folder full of them.
const MAX_NUMBERED: u32 = 999;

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
    save_file(&path, raw_body(&request)?)
}

/// Writes the request's body as a new file called `x-workdesk-name` in the folder `x-workdesk-folder` (from the open
/// dialog, so the user chose it), never replacing a file: when the name is taken the file becomes `name (2).ext`,
/// `name (3).ext`… Resolves with the path written. This is how a tool saves a batch (converted images) in one go.
#[tauri::command]
pub async fn files_save_to_folder(request: Request<'_>) -> CmdResult<String> {
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok());
    let folder = header(FOLDER_HEADER)
        .and_then(decode)
        .map(PathBuf::from)
        .ok_or_else(|| {
            CmdError::new(
                "invalid",
                format!("No folder to save to: the {FOLDER_HEADER} header must hold the folder chosen in the dialog."),
            )
        })?;
    let name = header(NAME_HEADER).and_then(decode).ok_or_else(|| {
        CmdError::new(
            "invalid",
            format!("No file name: the {NAME_HEADER} header must hold the name to save as."),
        )
    })?;
    let path = save_new_file(&folder, &name, raw_body(&request)?)?;
    Ok(path.to_string_lossy().into_owned())
}

fn raw_body<'a>(request: &'a Request<'_>) -> CmdResult<&'a [u8]> {
    match request.body() {
        InvokeBody::Raw(bytes) => Ok(bytes),
        _ => Err(CmdError::new(
            "invalid",
            "The file's contents must be sent as bytes; nothing was written.",
        )),
    }
}

/// A percent-encoded header value (`encodeURIComponent`) as text; `None` when it is empty or not UTF-8.
fn decode(value: &str) -> Option<String> {
    percent_decode_str(value)
        .decode_utf8()
        .ok()
        .filter(|v| !v.is_empty())
        .map(|v| v.into_owned())
}

fn path_from_header(header: Option<&str>) -> CmdResult<PathBuf> {
    header.and_then(decode).map(PathBuf::from).ok_or_else(|| {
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
    std::fs::write(path, bytes).map_err(|e| cant_save(path, &e))
}

/// Creates `name` in `folder` and writes `bytes` to it; a taken name gets a number (`photo (2).png`). The name must
/// be a plain file name: no folder in it, so nothing lands outside the folder that was chosen.
fn save_new_file(folder: &Path, name: &str, bytes: &[u8]) -> CmdResult<PathBuf> {
    let plain = Path::new(name).file_name().is_some_and(|n| n == name)
        && !name.contains(['/', '\\', '\0'])
        && !matches!(name, "." | "..");
    if !plain {
        return Err(CmdError::new(
            "invalid",
            format!("\"{name}\" isn't a file name: it can't hold a folder or a slash. Rename the file and save again."),
        ));
    }
    if !folder.is_dir() {
        return Err(CmdError::new(
            "invalid",
            format!(
                "\"{}\" isn't a folder. Choose a folder to save to.",
                folder.display()
            ),
        ));
    }
    let (stem, ext) = split_name(name);
    for n in 1..=MAX_NUMBERED {
        let candidate = if n == 1 {
            folder.join(name)
        } else {
            folder.join(format!("{stem} ({n}){ext}"))
        };
        let mut file = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(cant_save(&candidate, &e)),
        };
        return match file.write_all(bytes).and_then(|()| file.sync_all()) {
            Ok(()) => Ok(candidate),
            Err(e) => {
                drop(file);
                // A half-written file is worse than none; the error says what happened.
                let _ = std::fs::remove_file(&candidate);
                Err(cant_save(&candidate, &e))
            }
        };
    }
    Err(CmdError::new(
        "invalid",
        format!(
            "\"{}\" already holds {name} and {MAX_NUMBERED} numbered copies of it. Choose another folder.",
            folder.display()
        ),
    ))
}

/// `photo.png` → (`photo`, `.png`); a name without an extension, or one that starts with its only dot, keeps it all.
fn split_name(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => name.split_at(i),
        _ => (name, ""),
    }
}

fn cant_save(path: &Path, e: &std::io::Error) -> CmdError {
    CmdError::new(
        "invalid",
        format!(
            "Can't save to \"{}\": {e}. Choose another folder or file name.",
            path.display()
        ),
    )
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

    #[test]
    fn a_new_file_never_replaces_one() {
        let dir = tempfile::tempdir().unwrap();
        let first = save_new_file(dir.path(), "ảnh.png", b"one").unwrap();
        assert_eq!(first, dir.path().join("ảnh.png"));
        let second = save_new_file(dir.path(), "ảnh.png", b"two").unwrap();
        assert_eq!(second, dir.path().join("ảnh (2).png"));
        let third = save_new_file(dir.path(), "ảnh.png", b"").unwrap();
        assert_eq!(third, dir.path().join("ảnh (3).png"));
        assert_eq!(std::fs::read(&first).unwrap(), b"one");
        assert_eq!(std::fs::read(&second).unwrap(), b"two");
        assert_eq!(std::fs::read(&third).unwrap(), b"");

        assert_eq!(
            save_new_file(dir.path(), "README", b"x").unwrap(),
            dir.path().join("README")
        );
        assert_eq!(
            save_new_file(dir.path(), "README", b"x").unwrap(),
            dir.path().join("README (2)")
        );
        assert_eq!(
            save_new_file(dir.path(), ".env", b"x").unwrap(),
            dir.path().join(".env")
        );
        assert_eq!(
            save_new_file(dir.path(), ".env", b"x").unwrap(),
            dir.path().join(".env (2)")
        );
    }

    #[test]
    fn a_new_file_stays_in_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "../escape.png",
            "sub/photo.png",
            "sub\\photo.png",
            ".",
            "..",
            "a\0b",
        ] {
            let e = save_new_file(dir.path(), name, b"x").unwrap_err();
            assert_eq!(e.code, "invalid", "{name}");
            assert!(e.message.contains("file name"), "{}", e.message);
        }
        let e = save_new_file(&dir.path().join("missing"), "photo.png", b"x").unwrap_err();
        assert!(e.message.contains("folder"), "{}", e.message);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn splits_names() {
        assert_eq!(split_name("photo.png"), ("photo", ".png"));
        assert_eq!(split_name("archive.tar.gz"), ("archive.tar", ".gz"));
        assert_eq!(split_name("README"), ("README", ""));
        assert_eq!(split_name(".env"), (".env", ""));
    }
}
