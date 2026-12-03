//! The Microsoft Store copy of Workdesk (an MSIX package; DECISIONS D84–D86): whether this process runs from the
//! package, and the two paths that change when it does.
//!
//! A packaged process has a *package identity*. Windows then redirects the new files it creates under `%APPDATA%`
//! to a private per-package copy that File Explorer and unpackaged processes don't see, while files that already
//! exist there are changed in place. So the packaged app keeps its data folder in the package's `LocalState`
//! instead: a real folder, which Windows removes when the app is uninstalled (D85). And the executable lives in a
//! folder named after the package version (`C:\Program Files\WindowsApps\<package full name>\`), so Claude starts the
//! MCP server through the package's execution alias, whose path survives Store updates (D86).
//!
//! On macOS and Linux, and for an unpackaged Windows process (the NSIS install, a development build), the package
//! family name is `None` and so is every path here.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The execution alias declared in the package manifest (`packaging/msix/AppxManifest.xml`).
pub const EXECUTION_ALIAS: &str = "workdesk.exe";

/// The package family name of this process (`<Name>_<publisher hash>`), or `None` without a package identity.
/// Read once: a process never gains or loses its identity.
pub fn package_family_name() -> Option<&'static str> {
    static FAMILY: OnceLock<Option<String>> = OnceLock::new();
    FAMILY.get_or_init(imp::package_family_name).as_deref()
}

/// Whether this process runs from the Microsoft Store package (the Store then updates the app).
pub fn is_packaged() -> bool {
    package_family_name().is_some()
}

/// The package's `LocalState` folder, when packaged: the data folder of the Store copy.
pub fn local_state_dir() -> Option<PathBuf> {
    let family = package_family_name()?;
    Some(local_state_dir_in(&dirs::data_local_dir()?, family))
}

/// The execution alias Claude should start, when packaged: `%LOCALAPPDATA%\Microsoft\WindowsApps\workdesk.exe`.
pub fn execution_alias() -> Option<PathBuf> {
    package_family_name()?;
    Some(execution_alias_in(&dirs::data_local_dir()?))
}

/// `<local app data>\Packages\<family>\LocalState`.
pub fn local_state_dir_in(local_app_data: &Path, family: &str) -> PathBuf {
    local_app_data
        .join("Packages")
        .join(family)
        .join("LocalState")
}

/// `<local app data>\Microsoft\WindowsApps\workdesk.exe`.
pub fn execution_alias_in(local_app_data: &Path) -> PathBuf {
    local_app_data
        .join("Microsoft")
        .join("WindowsApps")
        .join(EXECUTION_ALIAS)
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::Storage::Packaging::Appx::{
        GetCurrentPackageFamilyName, PACKAGE_FAMILY_NAME_MAX_LENGTH,
    };

    /// `GetCurrentPackageFamilyName`: `APPMODEL_ERROR_NO_PACKAGE` (or any other failure) means no identity.
    pub fn package_family_name() -> Option<String> {
        // The maximum length plus the terminating NUL.
        let mut buf = [0u16; PACKAGE_FAMILY_NAME_MAX_LENGTH as usize + 1];
        let mut len = buf.len() as u32;
        // SAFETY: `buf` holds `len` UTF-16 units and outlives the call, which writes at most `len` of them.
        let rc = unsafe { GetCurrentPackageFamilyName(&mut len, buf.as_mut_ptr()) };
        if rc != ERROR_SUCCESS {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16(&buf[..end])
            .ok()
            .filter(|name| !name.is_empty())
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn package_family_name() -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_paths() {
        let local = Path::new("C:/Users/me/AppData/Local");
        let state = local_state_dir_in(local, "Workdesk_8wekyb3d8bbwe");
        assert!(state.starts_with(local));
        assert!(state.ends_with(Path::new("Packages/Workdesk_8wekyb3d8bbwe/LocalState")));
        let alias = execution_alias_in(local);
        assert!(alias.starts_with(local));
        assert!(alias.ends_with(Path::new("Microsoft/WindowsApps/workdesk.exe")));
    }

    #[cfg(not(windows))]
    #[test]
    fn never_packaged_outside_windows() {
        assert!(!is_packaged());
        assert_eq!(local_state_dir(), None);
        assert_eq!(execution_alias(), None);
    }
}
