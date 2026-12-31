//! Signed auto-update checks and install helpers for the desktop shell.
//! Headless tests cover version comparison, disabled checks, and placeholder keys.

use std::time::Duration;

use semver::Version;
use serde::Serialize;
use tauri::{AppHandle, Runtime};
use tauri_plugin_updater::{Error as UpdaterError, UpdaterExt};

/// GitHub Releases endpoint that serves the signed `latest.json` manifest.
pub const UPDATE_ENDPOINT: &str =
    "https://github.com/krxshp/farhop/releases/latest/download/latest.json";

/// Compile-time placeholder public key. Replace this in `tauri.conf.json`
/// with the production minisign public key before publishing signed updates.
/// The matching private key was never stored in this repository.
pub const PLACEHOLDER_UPDATER_PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDQ5MDk5OTlCQTIzMEE3QTkKUldTcHB6Q2ltNWtKU1g0dXBaRXNRbUl3ZVBZMXlmS0lKaGp5K0FUaTBwNnFSWUtGc2YzM25KUE0K";

const CHECK_TIMEOUT: Duration = Duration::from_secs(20);

/// Structured result returned by update check and install commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateCheckResult {
    pub status: UpdateStatus,
    pub current_version: String,
    pub available_version: Option<String>,
    pub notes: Option<String>,
    pub message: String,
}

/// High-level outcome of an update check or install attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateStatus {
    UpToDate,
    Available,
    Disabled,
    Unconfigured,
    Error,
}

impl UpdateCheckResult {
    fn new(
        status: UpdateStatus,
        current_version: impl Into<String>,
        available_version: Option<String>,
        notes: Option<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            status,
            current_version: current_version.into(),
            available_version,
            notes,
            message: message.into(),
        }
    }

    /// Current app version with no remote update pending.
    pub fn up_to_date(current_version: impl Into<String>) -> Self {
        let current_version = current_version.into();
        Self::new(
            UpdateStatus::UpToDate,
            current_version.clone(),
            None,
            None,
            format!("Farhop {current_version} is up to date."),
        )
    }

    /// A newer signed release is available.
    pub fn available(
        current_version: impl Into<String>,
        available_version: impl Into<String>,
        notes: Option<String>,
    ) -> Self {
        let current_version = current_version.into();
        let available_version = available_version.into();
        Self::new(
            UpdateStatus::Available,
            current_version,
            Some(available_version.clone()),
            notes,
            format!("Farhop {available_version} is available. Install it when you are ready to restart."),
        )
    }

    /// Automatic checks are turned off.
    pub fn disabled(current_version: impl Into<String>) -> Self {
        Self::new(
            UpdateStatus::Disabled,
            current_version,
            None,
            None,
            "Automatic update checks are disabled.",
        )
    }

    /// Signing key or release feed is not ready yet.
    pub fn unconfigured(current_version: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(
            UpdateStatus::Unconfigured,
            current_version,
            None,
            None,
            message,
        )
    }

    /// Recoverable failure that must never crash the app.
    pub fn error(current_version: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(UpdateStatus::Error, current_version, None, None, message)
    }
}

/// Returns true when `available` is a newer semantic version than `current`.
pub fn is_newer_version(current: &str, available: &str) -> Result<bool, String> {
    let current = parse_version(current)?;
    let available = parse_version(available)?;
    Ok(available > current)
}

/// Automatic checks run only when the setting is on. Manual checks still run.
pub fn should_run_update_check(auto_update_enabled: bool, manual: bool) -> bool {
    manual || auto_update_enabled
}

/// True when the baked-in updater public key is missing or still the placeholder.
pub fn pubkey_is_unconfigured(pubkey: &str) -> bool {
    let trimmed = pubkey.trim();
    trimmed.is_empty() || trimmed == PLACEHOLDER_UPDATER_PUBKEY
}

/// Reads the updater public key from the Tauri plugin config.
pub fn configured_pubkey<R: Runtime>(app: &AppHandle<R>) -> String {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|value| value.get("pubkey"))
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string()
}

/// Maps updater plugin failures to a non-crashing structured result.
pub fn map_updater_error(current_version: &str, error: &UpdaterError) -> UpdateCheckResult {
    match error {
        UpdaterError::ReleaseNotFound => UpdateCheckResult::error(
            current_version,
            "No published Farhop release is available yet. Draft releases stay hidden until they are published.",
        ),
        UpdaterError::EmptyEndpoints => UpdateCheckResult::unconfigured(
            current_version,
            "No update endpoint is configured.",
        ),
        other => UpdateCheckResult::error(
            current_version,
            format!("Could not check for updates: {other}"),
        ),
    }
}

/// Checks GitHub Releases for a newer signed build.
pub async fn check_for_updates<R: Runtime>(
    app: &AppHandle<R>,
    auto_update_enabled: bool,
    manual: bool,
) -> UpdateCheckResult {
    let current_version = current_app_version(app);
    if !should_run_update_check(auto_update_enabled, manual) {
        return UpdateCheckResult::disabled(current_version);
    }
    if pubkey_is_unconfigured(&configured_pubkey(app)) {
        return UpdateCheckResult::unconfigured(
            current_version,
            "Signed updates are not configured yet. Replace the placeholder updater public key before publishing a signed release.",
        );
    }

    let updater = match app
        .updater_builder()
        .timeout(CHECK_TIMEOUT)
        .restart_after_install(false)
        .build()
    {
        Ok(updater) => updater,
        Err(error) => return map_updater_error(&current_version, &error),
    };

    match updater.check().await {
        Ok(Some(update)) => {
            if is_newer_version(&current_version, &update.version).unwrap_or(true) {
                UpdateCheckResult::available(current_version, update.version, update.body)
            } else {
                UpdateCheckResult::up_to_date(current_version)
            }
        }
        Ok(None) => UpdateCheckResult::up_to_date(current_version),
        Err(error) => map_updater_error(&current_version, &error),
    }
}

/// Downloads and installs a pending update without restarting the session on macOS or Linux.
///
/// On Windows the NSIS/MSI installer still closes the app, which is a platform limitation.
pub async fn install_update<R: Runtime>(app: &AppHandle<R>) -> UpdateCheckResult {
    let current_version = current_app_version(app);
    if pubkey_is_unconfigured(&configured_pubkey(app)) {
        return UpdateCheckResult::unconfigured(
            current_version,
            "Signed updates are not configured yet. Replace the placeholder updater public key before publishing a signed release.",
        );
    }

    let updater = match app
        .updater_builder()
        .timeout(CHECK_TIMEOUT)
        .restart_after_install(false)
        .build()
    {
        Ok(updater) => updater,
        Err(error) => return map_updater_error(&current_version, &error),
    };

    match updater.check().await {
        Ok(Some(update)) => {
            let available_version = update.version.clone();
            let notes = update.body.clone();
            match update
                .restart_after_install(false)
                .download_and_install(|_, _| {}, || {})
                .await
            {
                Ok(()) => UpdateCheckResult {
                    status: UpdateStatus::Available,
                    current_version,
                    available_version: Some(available_version.clone()),
                    notes,
                    message: format!(
                        "Farhop {available_version} was installed. Restart Farhop to finish updating."
                    ),
                },
                Err(error) => map_updater_error(&current_app_version(app), &error),
            }
        }
        Ok(None) => UpdateCheckResult::up_to_date(current_version),
        Err(error) => map_updater_error(&current_version, &error),
    }
}

fn current_app_version<R: Runtime>(app: &AppHandle<R>) -> String {
    app.package_info().version.to_string()
}

fn parse_version(value: &str) -> Result<Version, String> {
    let trimmed = value.trim().trim_start_matches('v');
    Version::parse(trimmed).map_err(|err| format!("Invalid version '{value}': {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_accepts_semver_and_v_prefix() {
        assert!(is_newer_version("0.1.0", "0.1.1").unwrap());
        assert!(is_newer_version("v0.1.0", "0.2.0").unwrap());
        assert!(!is_newer_version("0.2.0", "0.2.0").unwrap());
        assert!(!is_newer_version("0.2.0", "0.1.9").unwrap());
        assert!(is_newer_version("0.1.0", "not-a-version").is_err());
    }

    #[test]
    fn disabled_setting_blocks_only_automatic_checks() {
        assert!(!should_run_update_check(false, false));
        assert!(should_run_update_check(false, true));
        assert!(should_run_update_check(true, false));
        let result = UpdateCheckResult::disabled("0.1.0");
        assert_eq!(result.status, UpdateStatus::Disabled);
        assert_eq!(result.current_version, "0.1.0");
        assert!(result.available_version.is_none());
    }

    #[test]
    fn placeholder_or_empty_pubkey_is_unconfigured() {
        assert!(pubkey_is_unconfigured(""));
        assert!(pubkey_is_unconfigured("   "));
        assert!(pubkey_is_unconfigured(PLACEHOLDER_UPDATER_PUBKEY));
        assert!(!pubkey_is_unconfigured("production-public-key"));
        let result =
            UpdateCheckResult::unconfigured("0.1.0", "Signed updates are not configured yet.");
        assert_eq!(result.status, UpdateStatus::Unconfigured);
    }

    #[test]
    fn update_check_result_serializes_status_strings() {
        let available = UpdateCheckResult::available("0.1.0", "0.2.0", Some("Fixes".into()));
        let json = serde_json::to_value(&available).unwrap();
        assert_eq!(json["status"], "available");
        assert_eq!(json["current_version"], "0.1.0");
        assert_eq!(json["available_version"], "0.2.0");
        assert_eq!(json["notes"], "Fixes");

        let up_to_date = serde_json::to_value(UpdateCheckResult::up_to_date("0.1.0")).unwrap();
        assert_eq!(up_to_date["status"], "up_to_date");

        let error = serde_json::to_value(UpdateCheckResult::error(
            "0.1.0",
            "No published Farhop release is available yet.",
        ))
        .unwrap();
        assert_eq!(error["status"], "error");
    }

    #[test]
    fn missing_release_maps_to_error_without_panicking() {
        let result = map_updater_error("0.1.0", &UpdaterError::ReleaseNotFound);
        assert_eq!(result.status, UpdateStatus::Error);
        assert!(result.message.contains("Draft releases"));
    }
}
