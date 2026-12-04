//! Auto-update (same approach as Rocketly): check the release feed, download and verify the update in the
//! background (minisign, public key in `tauri.conf.json`, `requireSignedVersion`), install it when the user
//! agrees, then restart.
//!
//! Only installed builds can replace themselves (Windows NSIS, macOS .app, Linux AppImage); development builds,
//! a bare binary and the Microsoft Store copy (which the Store updates, DECISIONS D84) report `supported: false` and
//! never touch the network.

use std::sync::{Mutex, OnceLock};

use semver::Version;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Overrides the update feed URL (testing, mirrors). Updates must still be signed with the embedded key.
pub const ENDPOINT_ENV: &str = "WORKDESK_UPDATER_ENDPOINT";

/// The update found by the last check and, once downloaded and verified, its bytes.
#[derive(Default)]
pub struct UpdaterState {
    pending: Mutex<Option<Update>>,
    downloaded: Mutex<Option<Downloaded>>,
}

struct Downloaded {
    version: String,
    bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSupport {
    pub supported: bool,
    pub current_version: String,
    /// Why this build cannot update itself.
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub current_version: String,
    /// Release date, ms since the epoch.
    pub date: Option<i64>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

/// Failure of an update step, already phrased for the UI.
#[derive(Debug)]
pub struct UpdateError(pub String);

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether the feed's version should replace the running one: strictly newer, and no pre-release unless this
/// build is a pre-release itself. Never a downgrade.
pub fn is_newer(current: &Version, remote: &Version) -> bool {
    if remote <= current {
        return false;
    }
    remote.pre.is_empty() || !current.pre.is_empty()
}

/// `e` followed by its sources (reqwest's own message stops at "error sending request"; the useful part —
/// DNS, TLS, proxy, timeout — is in the chain).
fn error_chain(e: &dyn std::error::Error) -> String {
    let mut out = e.to_string();
    let mut cur = e.source();
    while let Some(c) = cur {
        let text = c.to_string();
        if !out.contains(&text) {
            out.push_str(": ");
            out.push_str(&text);
        }
        cur = c.source();
    }
    out
}

/// The innermost cause, shortened for the UI.
fn root_cause(e: &dyn std::error::Error) -> String {
    let mut cur = e;
    while let Some(c) = cur.source() {
        cur = c;
    }
    let text = cur.to_string();
    match text.char_indices().nth(160) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text,
    }
}

fn friendly(e: tauri_plugin_updater::Error) -> UpdateError {
    use tauri_plugin_updater::Error as E;
    let msg = match &e {
        E::Reqwest(_) | E::Network(_) if root_cause(&e).contains("UnknownIssuer") => {
            "This device doesn't trust the update server's certificate — usually a company proxy or antivirus that \
             inspects HTTPS. Install its root certificate, or download the new version from GitHub."
                .into()
        }
        E::Reqwest(_) | E::Network(_) => format!(
            "Can't reach the update server ({}). Check your connection and try again.",
            root_cause(&e).trim_matches('`')
        ),
        E::Minisign(_) | E::SignedVersionMismatch { .. } | E::MissingSignedVersion => {
            "The downloaded update could not be verified, so it was discarded.".into()
        }
        E::ReleaseNotFound | E::TargetNotFound(_) | E::TargetsNotFound(_) => {
            "No update is published for this platform yet.".into()
        }
        other => format!("Update failed: {other}"),
    };
    tracing::error!("updater: {}", error_chain(&e));
    UpdateError(msg)
}

/// Whether this build can update itself. `store` = runs from the Microsoft Store package; `bundled` = an installer
/// type was baked in by the bundler. The Store copy never runs our updater: the NSIS installer it downloads would
/// install a second copy next to the Store one.
pub fn support_for(
    current_version: String,
    debug: bool,
    store: bool,
    bundled: bool,
) -> UpdateSupport {
    let reason = if store {
        Some("Workdesk from the Microsoft Store is updated by the Store.".to_string())
    } else if debug {
        Some("Development builds don't update themselves.".to_string())
    } else if !bundled {
        Some(
            "This copy of Workdesk wasn't installed with an installer, so it can't update itself. \
             Download the latest version from GitHub."
                .to_string(),
        )
    } else {
        None
    };
    UpdateSupport {
        supported: reason.is_none(),
        current_version,
        reason,
    }
}

pub fn support<R: Runtime>(app: &AppHandle<R>) -> UpdateSupport {
    support_for(
        app.package_info().version.to_string(),
        cfg!(debug_assertions),
        workdesk_core::packaged::is_packaged(),
        tauri::utils::platform::bundle_type().is_some(),
    )
}

/// Mozilla's root CAs (parsed once), trusted in addition to the OS store (Windows PCs with automatic root
/// updates disabled can lack the roots behind github.com; updates are minisign-verified regardless).
fn bundled_roots() -> &'static [reqwest::Certificate] {
    static ROOTS: OnceLock<Vec<reqwest::Certificate>> = OnceLock::new();
    ROOTS.get_or_init(|| {
        webpki_root_certs::TLS_SERVER_ROOT_CERTS
            .iter()
            .filter_map(|c| reqwest::Certificate::from_der(c).ok())
            .collect()
    })
}

fn with_bundled_roots(client: reqwest::ClientBuilder) -> reqwest::ClientBuilder {
    client.tls_certs_merge(bundled_roots().iter().cloned())
}

fn updater<R: Runtime>(app: &AppHandle<R>) -> Result<tauri_plugin_updater::Updater, UpdateError> {
    let mut builder = app
        .updater_builder()
        .configure_client(with_bundled_roots)
        .version_comparator(|current, remote| is_newer(&current, &remote.version));
    if let Some(url) = std::env::var(ENDPOINT_ENV)
        .ok()
        .filter(|u| !u.trim().is_empty())
    {
        let url = url
            .trim()
            .parse()
            .map_err(|_| UpdateError(format!("{ENDPOINT_ENV} is not a valid URL.")))?;
        builder = builder.endpoints(vec![url]).map_err(friendly)?;
    }
    builder.build().map_err(friendly)
}

impl UpdaterState {
    /// Asks the feed for a newer version. `None` = up to date.
    pub async fn check<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> Result<Option<UpdateInfo>, UpdateError> {
        let s = support(app);
        if !s.supported {
            return Err(UpdateError(s.reason.unwrap_or_default()));
        }
        let update = updater(app)?.check().await.map_err(friendly)?;
        let info = update.as_ref().map(|u| UpdateInfo {
            version: u.version.clone(),
            current_version: u.current_version.clone(),
            date: u
                .date
                .map(|d| (d.unix_timestamp_nanos() / 1_000_000) as i64),
            notes: u.body.clone().filter(|b| !b.trim().is_empty()),
        });
        match &info {
            Some(i) => tracing::info!(version = %i.version, "update available"),
            None => tracing::info!("no update available"),
        }
        *self.pending.lock().unwrap_or_else(|e| e.into_inner()) = update;
        Ok(info)
    }

    /// Downloads and verifies the update found by [`Self::check`], reporting progress (at most ~every 1%).
    pub async fn download(
        &self,
        on_progress: &Channel<UpdateProgress>,
    ) -> Result<String, UpdateError> {
        let update = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| UpdateError("Check for updates first.".into()))?;
        if let Some(d) = self
            .downloaded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            if d.version == update.version {
                return Ok(d.version.clone());
            }
        }
        let mut downloaded: u64 = 0;
        let mut last_sent: u64 = 0;
        let bytes = update
            .download(
                |chunk, total| {
                    downloaded += chunk as u64;
                    let step = total.map(|t| (t / 100).max(1)).unwrap_or(256 * 1024);
                    if downloaded - last_sent >= step || total == Some(downloaded) {
                        last_sent = downloaded;
                        let _ = on_progress.send(UpdateProgress { downloaded, total });
                    }
                },
                || {},
            )
            .await
            .map_err(friendly)?;
        tracing::info!(version = %update.version, size = bytes.len(), "update downloaded and verified");
        *self.downloaded.lock().unwrap_or_else(|e| e.into_inner()) = Some(Downloaded {
            version: update.version.clone(),
            bytes,
        });
        Ok(update.version)
    }

    /// Installs the downloaded update and restarts the app (on Windows the installer closes the app itself).
    pub fn install_and_restart<R: Runtime>(&self, app: &AppHandle<R>) -> Result<(), UpdateError> {
        let update = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| UpdateError("Check for updates first.".into()))?;
        let downloaded = self
            .downloaded
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let Some(d) = downloaded.filter(|d| d.version == update.version) else {
            return Err(UpdateError("Download the update first.".into()));
        };
        tracing::info!(version = %d.version, "installing update");
        // The person asked for this restart: the new copy shows its window even if this one started in the tray.
        crate::background::show_window_after_restart(app, true);
        if let Err(e) = update.install(&d.bytes) {
            crate::background::show_window_after_restart(app, false);
            return Err(friendly(e));
        }
        app.restart()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn only_strictly_newer_stable_versions_install() {
        assert!(is_newer(&v("0.1.0"), &v("0.1.1")));
        assert!(is_newer(&v("0.1.9"), &v("0.2.0")));
        assert!(is_newer(&v("0.9.0"), &v("1.0.0")));
        assert!(!is_newer(&v("0.1.1"), &v("0.1.1")), "same version");
        assert!(!is_newer(&v("0.1.1"), &v("0.1.0")), "never downgrade");
        assert!(
            !is_newer(&v("0.1.0"), &v("0.2.0-beta.1")),
            "stable ignores pre-releases"
        );
        assert!(is_newer(&v("0.2.0-beta.1"), &v("0.2.0-beta.2")));
        assert!(is_newer(&v("0.2.0-beta.2"), &v("0.2.0")));
    }

    #[test]
    fn only_installed_release_builds_update() {
        assert!(support_for("0.1.0".into(), false, false, true).supported);
        let dev = support_for("0.1.0".into(), true, false, true);
        assert!(!dev.supported && dev.reason.unwrap().contains("Development"));
        let bare = support_for("0.1.0".into(), false, false, false);
        assert!(!bare.supported && bare.reason.unwrap().contains("installer"));
    }

    #[test]
    fn the_store_copy_is_updated_by_the_store() {
        for (debug, bundled) in [(false, true), (false, false), (true, true)] {
            let s = support_for("1.0.0".into(), debug, true, bundled);
            assert!(!s.supported && s.reason.unwrap().contains("Microsoft Store"));
        }
    }

    #[test]
    fn network_errors_keep_their_cause() {
        let e =
            tauri_plugin_updater::Error::Network("Download request failed with status: 403".into());
        let msg = friendly(e).0;
        assert!(
            msg.contains("(Download request failed with status: 403)"),
            "{msg}"
        );
        let e = tauri_plugin_updater::Error::Network(
            "client error (Connect): invalid peer certificate: UnknownIssuer".into(),
        );
        assert!(friendly(e).0.contains("doesn't trust"));
    }

    #[test]
    fn updater_client_trusts_the_bundled_roots() {
        assert_eq!(
            bundled_roots().len(),
            webpki_root_certs::TLS_SERVER_ROOT_CERTS.len()
        );
        let _ = rustls::crypto::ring::default_provider().install_default();
        with_bundled_roots(reqwest::Client::builder())
            .build()
            .expect("client with the bundled roots");
    }
}
