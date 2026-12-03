//! Notes as `.md` files: a safe file name for exporting a note, and a note made from a Markdown file. A note's file
//! holds its body only; its title is the file name.

use std::path::Path;

use unicode_normalization::UnicodeNormalization;

use super::records::{insert_prepared, prepare};
use super::{get_note, NewNote, Note, MAX_BODY_BYTES, UNTITLED};
use crate::text::collapse_spaces;
use crate::{Error, Result, Store};

/// Longest file name stem [`note_file_name`] makes, in characters …
pub const MAX_FILE_NAME_CHARS: usize = 120;
/// … and in bytes of UTF-8 (Linux and macOS allow 255 bytes per name; this leaves room for a " (2)" a save dialog
/// may add, and for macOS's decomposed accents).
pub const MAX_FILE_NAME_BYTES: usize = 200;

/// Characters Windows (and, for `/` and `:`, macOS and Linux) doesn't allow in a file name.
const FORBIDDEN: &[char] = &['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

/// Names Windows reserves for devices, also with an extension ("con.md").
const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM0", "COM1", "COM2", "COM3", "COM4",
    "COM5", "COM6", "COM7", "COM8", "COM9", "COM¹", "COM²", "COM³", "LPT0", "LPT1", "LPT2", "LPT3",
    "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "LPT¹", "LPT²", "LPT³",
];

fn trim_dots_and_spaces(s: &str) -> &str {
    s.trim_matches(|c: char| c == '.' || c.is_whitespace())
}

/// A file name for a note titled `title`, safe on Windows, macOS and Linux, ending in `.md`: the characters
/// `<>:"/\|?*` and control characters are removed, spaces collapsed, leading and trailing dots and spaces trimmed,
/// a trailing ".md" not repeated, at most [`MAX_FILE_NAME_CHARS`] characters / [`MAX_FILE_NAME_BYTES`] bytes before
/// the extension, Windows device names ("CON", "lpt1", …) prefixed with `_`, and "Untitled" when nothing is left.
pub fn note_file_name(title: &str) -> String {
    let kept: String = title
        .nfc()
        .filter(|c| !c.is_control() && !FORBIDDEN.contains(c))
        .collect();
    let collapsed = collapse_spaces(&kept);
    let mut stem = trim_dots_and_spaces(&collapsed);
    if stem.len() >= 3 && stem.is_char_boundary(stem.len() - 3) {
        let (head, ext) = stem.split_at(stem.len() - 3);
        if ext.eq_ignore_ascii_case(".md") {
            stem = trim_dots_and_spaces(head);
        }
    }
    let mut cut = String::new();
    for c in stem.chars().take(MAX_FILE_NAME_CHARS) {
        if cut.len() + c.len_utf8() > MAX_FILE_NAME_BYTES {
            break;
        }
        cut.push(c);
    }
    let mut stem = trim_dots_and_spaces(&cut).to_string();
    if stem.is_empty() {
        stem = UNTITLED.to_string();
    }
    let device = stem.split('.').next().unwrap_or_default().trim_end();
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(device)) {
        stem.insert(0, '_');
    }
    format!("{stem}.md")
}

/// The note a Markdown file makes: the title is the file's name without its extension (`file_stem`), the body is
/// the file's text as it is, minus a leading byte order mark, with CRLF line endings turned into LF.
pub fn note_from_markdown(file_stem: &str, content: &str) -> NewNote {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    NewNote {
        title: Some(file_stem.to_string()),
        body: Some(content.replace("\r\n", "\n")),
        pinned: None,
    }
}

fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Writes a note's body to `path` (UTF-8, `\n` line endings), replacing the file.
pub fn export_note(store: &Store, note: &str, path: &Path) -> Result<()> {
    let n = get_note(store, note)?;
    std::fs::write(path, n.body.as_bytes()).map_err(|e| {
        Error::Invalid(format!(
            "Can't save the note to \"{}\": {e}. Choose another folder or file name.",
            path.display()
        ))
    })
}

/// Creates one note per Markdown file ([`note_from_markdown`]), in order, in one transaction. A file that can't be
/// read, is larger than 1 MiB or is not UTF-8 text fails the whole import with an `Invalid` error naming it, and
/// nothing is imported.
pub fn import_notes<P: AsRef<Path>>(store: &mut Store, paths: &[P]) -> Result<Vec<Note>> {
    let mut prepared = Vec::with_capacity(paths.len());
    for path in paths {
        let path = path.as_ref();
        let name = display_name(path);
        let fail = |why: String| Error::Invalid(format!("{why} Nothing was imported."));
        let too_large = || {
            fail(format!(
                "\"{name}\" is too large to import as a note (over 1 MB). Split it into smaller files."
            ))
        };
        let size = std::fs::metadata(path)
            .map_err(|e| fail(format!("Can't read \"{name}\": {e}.")))?
            .len();
        if size > MAX_BODY_BYTES as u64 {
            return Err(too_large());
        }
        let bytes =
            std::fs::read(path).map_err(|e| fail(format!("Can't read \"{name}\": {e}.")))?;
        if bytes.len() > MAX_BODY_BYTES {
            return Err(too_large());
        }
        let content = String::from_utf8(bytes).map_err(|_| {
            fail(format!(
                "\"{name}\" is not a UTF-8 text file, so it can't be imported as a note."
            ))
        })?;
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let note = prepare(&note_from_markdown(&stem, &content))
            .map_err(|e| fail(format!("\"{name}\": {e}")))?;
        prepared.push(note);
    }
    if prepared.is_empty() {
        return Ok(Vec::new());
    }
    insert_prepared(store, prepared)
}
