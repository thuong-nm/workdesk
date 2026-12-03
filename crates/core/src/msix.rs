//! The Microsoft Store build: an MSIX package (`app/msix/`, RELEASING.md → Microsoft Store).
//!
//! A packaged process has a *package identity*, and three things differ for it (DECISIONS D66–D68):
//! - **Data folder.** Windows virtualises a packaged app's writes under `%APPDATA%`: new files go to a private
//!   per-package folder while existing ones are changed in place, so a database created by the installer build
//!   would be split from its new `-wal` file. The Store build keeps its data folder in the package's own
//!   `LocalState` folder instead: a real folder that every process sees at the same path.
//! - **MCP launch path.** The package is installed under `C:\Program Files\WindowsApps\<name>_<version>_…`, a folder
//!   that changes with every update; Claude starts the MCP server through the package's app execution alias, whose
//!   path never changes (and which runs it with the package identity, so it opens the same data folder).
//! - **Updates.** The Store updates the app; the built-in updater stays off.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The app execution alias declared by `app/msix/AppxManifest.xml` (keep the two in step).
pub const EXECUTION_ALIAS: &str = "workdesk.exe";

/// The package family name (`<name>_<publisher hash>`) when this process runs from an MSIX package, else `None`.
/// Always `None` outside Windows.
pub fn family_name() -> Option<&'static str> {
    static NAME: OnceLock<Option<String>> = OnceLock::new();
    NAME.get_or_init(current_family_name).as_deref()
}

/// Whether this process runs from an MSIX package (the Microsoft Store build).
pub fn is_packaged() -> bool {
    family_name().is_some()
}

/// The Store build's data folder, `%LOCALAPPDATA%\Packages\<family>\LocalState`; `None` when not packaged.
pub fn data_dir() -> Option<PathBuf> {
    let family = family_name()?;
    Some(local_state_dir(&dirs::data_local_dir()?, family))
}

/// `<local app data>\Packages\<family>\LocalState`.
pub fn local_state_dir(local_app_data: &Path, family: &str) -> PathBuf {
    local_app_data
        .join("Packages")
        .join(family)
        .join("LocalState")
}

/// The stable path Claude starts the Store build's MCP server with, `%LOCALAPPDATA%\Microsoft\WindowsApps\workdesk.exe`;
/// `None` when not packaged.
pub fn execution_alias_path() -> Option<PathBuf> {
    if !is_packaged() {
        return None;
    }
    Some(alias_path(&dirs::data_local_dir()?))
}

/// `<local app data>\Microsoft\WindowsApps\workdesk.exe`.
pub fn alias_path(local_app_data: &Path) -> PathBuf {
    local_app_data
        .join("Microsoft")
        .join("WindowsApps")
        .join(EXECUTION_ALIAS)
}

#[cfg(windows)]
fn current_family_name() -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;

    // A family name has at most 64 characters (PACKAGE_FAMILY_NAME_MAX_LENGTH), plus the terminating NUL.
    let mut buf = [0u16; 128];
    let mut len = buf.len() as u32;
    // SAFETY: `len` is the capacity of `buf` in UTF-16 units; the call writes at most that many and sets `len` to
    // the number written (NUL included). An unpackaged process gets APPMODEL_ERROR_NO_PACKAGE and nothing written.
    let rc = unsafe { GetCurrentPackageFamilyName(&mut len, buf.as_mut_ptr()) };
    if rc != ERROR_SUCCESS {
        return None;
    }
    let written = &buf[..(len as usize).min(buf.len())];
    let name = String::from_utf16(written).ok()?;
    let name = name.trim_end_matches('\0');
    (!name.is_empty()).then(|| name.to_string())
}

#[cfg(not(windows))]
fn current_family_name() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packaged_paths() {
        let local = Path::new("/users/me/AppData/Local");
        assert_eq!(
            local_state_dir(local, "Workdesk_abc123"),
            Path::new("/users/me/AppData/Local/Packages/Workdesk_abc123/LocalState")
        );
        assert_eq!(
            alias_path(local),
            Path::new("/users/me/AppData/Local/Microsoft/WindowsApps/workdesk.exe")
        );
    }

    #[test]
    fn tests_do_not_run_packaged() {
        assert!(!is_packaged());
        assert_eq!(data_dir(), None);
        assert_eq!(execution_alias_path(), None);
    }
}
