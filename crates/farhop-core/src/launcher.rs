//! OS-agnostic launch planning, atomic RDP cache writes, and OS launch adapters.

use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::model::{AppSettings, Device, DeviceEndpoint, Protocol};
use crate::protocols::{
    build_anydesk_url, build_rdp_file_content, build_rustdesk_url, build_ssh_url, build_vnc_url,
    has_control_char, is_rdp_profile_path, normalize_anydesk_target, normalize_custom_url,
    normalize_rdp_profile_path, normalize_ssh_destination, normalize_username,
    parse_rdp_file_bytes, rustdesk_launch_target, split_host_and_port, ssh_port_for_cli,
    ProtocolError,
};

/// Default age after which unused cached `.rdp` files are pruned.
pub const DEFAULT_RDP_CACHE_MAX_AGE: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Hide any inherited console and detach from the parent process.
pub const WINDOWS_CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Detach a console process from its parent console.
pub const WINDOWS_DETACHED_PROCESS: u32 = 0x0000_0008;
/// Allocate a new visible console for a console process.
pub const WINDOWS_CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

/// Host operating system used when building a [`LaunchPlan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetOs {
    MacOs,
    Windows,
    Linux,
}

impl TargetOs {
    /// Returns the operating system this binary is running on.
    pub fn current() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            Self::Linux
        }
    }
}

/// Typed launch failures with user-facing messages.
#[derive(Debug, thiserror::Error)]
pub enum LaunchError {
    #[error("{0}")]
    Protocol(#[from] ProtocolError),
    #[error("Provide a host or .rdp file path for RDP.")]
    MissingRdpTarget,
    #[error("Only .rdp or .rdpw profile files can be opened.")]
    InvalidRdpProfile,
    #[error("Profile not found: {0}")]
    MissingRdpFile(String),
    #[error("Provide a host address for SSH.")]
    MissingSshHost,
    #[error("Provide a host address for VNC.")]
    MissingVncHost,
    #[error("Provide a RustDesk ID or host address.")]
    MissingRustDeskTarget,
    #[error("Provide a valid AnyDesk ID or alias.")]
    MissingAnyDeskTarget,
    #[error("Provide a valid remote URL.")]
    InvalidCustomUrl,
    #[error("Preferred app is invalid.")]
    InvalidPreferredApp,
    #[error("Launch program is missing.")]
    MissingProgram,
    #[error("Could not write the RDP cache: {0}")]
    Cache(String),
    #[error("Could not launch: {0}")]
    Spawn(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// Connection fields used to build a [`LaunchPlan`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaunchTarget {
    pub label: String,
    pub protocol: Protocol,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    pub rdp_file: Option<String>,
    pub rustdesk_id: Option<String>,
    pub anydesk_id: Option<String>,
    pub custom_url: Option<String>,
    pub ssh_alias: Option<String>,
}

impl LaunchTarget {
    /// Builds a launch target from a device and one of its endpoints.
    pub fn from_device_and_endpoint(device: &Device, endpoint: &DeviceEndpoint) -> Self {
        Self {
            label: device
                .nickname
                .clone()
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| device.display_name.clone()),
            protocol: endpoint.protocol,
            host: endpoint.host.clone(),
            port: endpoint.port,
            username: endpoint.username.clone(),
            rdp_file: endpoint.rdp_file_path.clone(),
            rustdesk_id: endpoint.rustdesk_id.clone(),
            anydesk_id: endpoint.anydesk_id.clone(),
            custom_url: endpoint.custom_url.clone(),
            ssh_alias: endpoint.ssh_alias.clone(),
        }
    }

    /// Resolves an SSH config host for a protocol override.
    ///
    /// SSH keeps the `Host` alias so `IdentityFile` and `ProxyJump` still apply.
    /// RDP, VNC, and RustDesk use `hostname` (`HostName`) when provided, otherwise
    /// the existing `host`. SSH ports are not carried over to other protocols.
    pub fn resolve_ssh_host_for_non_ssh_protocol(
        &self,
        protocol: Protocol,
        hostname: Option<&str>,
    ) -> Self {
        let mut resolved = self.clone();
        resolved.protocol = protocol;
        if protocol == Protocol::Ssh {
            return resolved;
        }
        if matches!(protocol, Protocol::Rdp | Protocol::Vnc | Protocol::RustDesk) {
            if let Some(name) = hostname.map(str::trim).filter(|value| !value.is_empty()) {
                resolved.host = Some(name.to_string());
            }
            if self.protocol == Protocol::Ssh {
                resolved.port = None;
            }
        }
        resolved
    }
}

/// Pure, serializable description of how to open a connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LaunchPlan {
    Command {
        program: String,
        args: Vec<String>,
        generated_rdp_file: Option<PathBuf>,
    },
    OpenUri {
        uri: String,
        app: Option<String>,
    },
    OpenFile {
        path: PathBuf,
        app: Option<String>,
    },
}

/// Executes a [`LaunchPlan`] on the current machine or a test double.
pub trait OsLauncher {
    fn execute(&self, plan: &LaunchPlan) -> Result<(), LaunchError>;
}

/// Spawns native processes with argv arrays. Never uses a shell.
#[derive(Debug, Default, Clone, Copy)]
pub struct NativeOsLauncher;

impl OsLauncher for NativeOsLauncher {
    fn execute(&self, plan: &LaunchPlan) -> Result<(), LaunchError> {
        match plan {
            LaunchPlan::Command { program, args, .. } => spawn_command(program, args),
            LaunchPlan::OpenUri { uri, app } => execute_open_uri(uri, app.as_deref()),
            LaunchPlan::OpenFile { path, app } => execute_open_file(path, app.as_deref()),
        }
    }
}

/// How Farhop should spawn a Windows process for a launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowsSpawnMode {
    /// GUI clients keep detached, no-window process flags.
    Detached,
    /// Console SSH clients get a new visible console window.
    VisibleConsole,
}

/// Returns the Windows spawn mode for a program name or path.
pub fn windows_spawn_mode_for_program(program: &str) -> WindowsSpawnMode {
    if is_windows_console_ssh_client(program) {
        WindowsSpawnMode::VisibleConsole
    } else {
        WindowsSpawnMode::Detached
    }
}

/// Returns the Windows spawn mode for a [`LaunchPlan`].
pub fn windows_spawn_mode_for_plan(plan: &LaunchPlan) -> WindowsSpawnMode {
    match plan {
        LaunchPlan::Command { program, .. } => windows_spawn_mode_for_program(program),
        LaunchPlan::OpenUri { .. } | LaunchPlan::OpenFile { .. } => WindowsSpawnMode::Detached,
    }
}

/// Returns the `CreateProcess` flags for a Windows spawn mode.
pub fn windows_creation_flags(mode: WindowsSpawnMode) -> u32 {
    match mode {
        WindowsSpawnMode::Detached => WINDOWS_CREATE_NO_WINDOW | WINDOWS_DETACHED_PROCESS,
        WindowsSpawnMode::VisibleConsole => WINDOWS_CREATE_NEW_CONSOLE,
    }
}

/// Finds Windows Terminal on `PATH`, then in the WindowsApps install path.
pub fn find_windows_terminal() -> Option<String> {
    let path = std::env::var_os("PATH");
    let local_app_data = std::env::var_os("LOCALAPPDATA");
    find_windows_terminal_in(path.as_deref(), local_app_data.as_deref().map(Path::new))
}

/// Testable Windows Terminal lookup using explicit PATH and Local AppData values.
pub fn find_windows_terminal_in(
    path_var: Option<&OsStr>,
    local_app_data: Option<&Path>,
) -> Option<String> {
    if let Some(paths) = path_var {
        for dir in std::env::split_paths(paths) {
            for name in ["wt.exe", "wt"] {
                let candidate = dir.join(name);
                if program_file_exists(&candidate) {
                    return Some(path_to_arg(&candidate));
                }
            }
        }
    }
    let local_app_data = local_app_data?;
    let candidate = local_app_data
        .join("Microsoft")
        .join("WindowsApps")
        .join("wt.exe");
    if program_file_exists(&candidate) {
        Some(path_to_arg(&candidate))
    } else {
        None
    }
}

/// Records executed plans for headless tests.
#[derive(Debug, Default)]
pub struct MockOsLauncher {
    plans: Mutex<Vec<LaunchPlan>>,
}

impl MockOsLauncher {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn executed(&self) -> Vec<LaunchPlan> {
        self.plans
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

impl OsLauncher for MockOsLauncher {
    fn execute(&self, plan: &LaunchPlan) -> Result<(), LaunchError> {
        self.plans
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(plan.clone());
        Ok(())
    }
}

/// Writes and prunes generated `.rdp` files in the app cache directory.
pub struct RdpCache;

impl RdpCache {
    /// Writes an ad-hoc `.rdp` file into `cache_dir` using a content hash filename.
    pub fn write_cached_rdp_file(
        cache_dir: &Path,
        label: &str,
        host: &str,
        port: Option<u16>,
        username: Option<&str>,
    ) -> Result<PathBuf, LaunchError> {
        write_cached_rdp_file(cache_dir, label, host, port, username)
    }

    /// Deletes unused cached `.rdp` files older than `max_age`.
    pub fn prune_stale_rdp_files(
        cache_dir: &Path,
        max_age: Duration,
    ) -> Result<usize, LaunchError> {
        prune_stale_rdp_files(cache_dir, max_age)
    }
}

/// Writes `<slug>-<sha256-24>.rdp` atomically via a `.tmp` file and rename.
pub fn write_cached_rdp_file(
    cache_dir: &Path,
    label: &str,
    host: &str,
    port: Option<u16>,
    username: Option<&str>,
) -> Result<PathBuf, LaunchError> {
    let content = build_rdp_file_content(host, port, username)?;
    fs::create_dir_all(cache_dir).map_err(|err| LaunchError::Cache(err.to_string()))?;
    let digest = sha256_hex24(&content);
    let file_path = cache_dir.join(format!("{}-{digest}.rdp", slugify_label(label)));
    if file_path.is_file() {
        set_user_only_permissions(&file_path)?;
        return Ok(file_path);
    }

    let temporary_path = cache_dir.join(format!("{}.tmp", Uuid::new_v4()));
    let write_result = (|| -> Result<(), LaunchError> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&temporary_path)
            .map_err(|err| LaunchError::Cache(err.to_string()))?;
        file.write_all(content.as_bytes())
            .map_err(|err| LaunchError::Cache(err.to_string()))?;
        file.sync_all()
            .map_err(|err| LaunchError::Cache(err.to_string()))?;
        set_user_only_permissions(&temporary_path)?;
        match fs::rename(&temporary_path, &file_path) {
            Ok(()) => Ok(()),
            Err(_) if file_path.is_file() => Ok(()),
            Err(err) => Err(LaunchError::Cache(err.to_string())),
        }
    })();

    let _ = fs::remove_file(&temporary_path);
    write_result?;
    set_user_only_permissions(&file_path)?;
    Ok(file_path)
}

/// Prunes unused `.rdp` files in `cache_dir` older than `max_age`.
pub fn prune_stale_rdp_files(cache_dir: &Path, max_age: Duration) -> Result<usize, LaunchError> {
    if !cache_dir.is_dir() {
        return Ok(0);
    }
    let cutoff = SystemTime::now()
        .checked_sub(max_age)
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let mut pruned = 0;
    for entry in fs::read_dir(cache_dir).map_err(|err| LaunchError::Cache(err.to_string()))? {
        let entry = entry.map_err(|err| LaunchError::Cache(err.to_string()))?;
        let path = entry.path();
        let is_rdp = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.eq_ignore_ascii_case("rdp"))
            .unwrap_or(false);
        if !is_rdp || !path.is_file() {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .map_err(|err| LaunchError::Cache(err.to_string()))?;
        if modified <= cutoff {
            fs::remove_file(&path).map_err(|err| LaunchError::Cache(err.to_string()))?;
            pruned += 1;
        }
    }
    Ok(pruned)
}

/// Builds a headlessly testable launch plan. Never constructs a shell string.
pub fn build_launch_plan(
    target: &LaunchTarget,
    protocol_override: Option<Protocol>,
    settings: &AppSettings,
    os: TargetOs,
    rdp_cache_dir: &Path,
) -> Result<LaunchPlan, LaunchError> {
    let protocol = protocol_override.unwrap_or(target.protocol);
    let resolved = target.resolve_ssh_host_for_non_ssh_protocol(protocol, target.host.as_deref());

    match protocol {
        Protocol::Rdp => plan_rdp(&resolved, settings, os, rdp_cache_dir),
        Protocol::Ssh => plan_ssh(&resolved, settings, os),
        Protocol::Vnc => plan_vnc(&resolved, settings, os),
        Protocol::RustDesk => plan_rustdesk(&resolved, settings, os),
        Protocol::AnyDesk => plan_anydesk(&resolved, settings, os),
        Protocol::Url => plan_custom_url(&resolved, settings, os),
    }
}

fn plan_rdp(
    target: &LaunchTarget,
    settings: &AppSettings,
    os: TargetOs,
    rdp_cache_dir: &Path,
) -> Result<LaunchPlan, LaunchError> {
    let preferred = validated_preferred_app(settings.preferred_apps.rdp.as_deref())?;
    let (path, generated) = resolve_rdp_path(target, rdp_cache_dir)?;
    match os {
        TargetOs::MacOs => Ok(LaunchPlan::OpenFile {
            path,
            app: Some(preferred.unwrap_or_else(|| "Windows App".to_string())),
        }),
        TargetOs::Windows => {
            let program = preferred.unwrap_or_else(|| "mstsc.exe".to_string());
            Ok(LaunchPlan::Command {
                program,
                args: vec![path_to_arg(&path)],
                generated_rdp_file: generated,
            })
        }
        TargetOs::Linux => {
            if let Some(program) = preferred {
                let args = linux_rdp_args(&program, &path);
                Ok(LaunchPlan::Command {
                    program,
                    args,
                    generated_rdp_file: generated,
                })
            } else {
                Ok(LaunchPlan::Command {
                    program: "remmina".to_string(),
                    args: vec!["-c".to_string(), path_to_arg(&path)],
                    generated_rdp_file: generated,
                })
            }
        }
    }
}

fn resolve_rdp_path(
    target: &LaunchTarget,
    rdp_cache_dir: &Path,
) -> Result<(PathBuf, Option<PathBuf>), LaunchError> {
    let connect_host = rdp_connect_host(target);
    if let Some(rdp_file) = target
        .rdp_file
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let normalized =
            normalize_rdp_profile_path(rdp_file).ok_or(LaunchError::InvalidRdpProfile)?;
        if !is_rdp_profile_path(&normalized) {
            return Err(LaunchError::InvalidRdpProfile);
        }
        let path = PathBuf::from(&normalized);
        if should_open_saved_rdp_profile(&path, connect_host.as_deref()) {
            if !path.is_file() {
                return Err(LaunchError::MissingRdpFile(normalized));
            }
            return Ok((path, None));
        }
    }

    let host = connect_host.ok_or(LaunchError::MissingRdpTarget)?;
    let cached = write_cached_rdp_file(
        rdp_cache_dir,
        &target.label,
        &host,
        target.port,
        target.username.as_deref(),
    )?;
    Ok((cached.clone(), Some(cached)))
}

/// Opens the saved profile unless a connect host differs from that profile.
///
/// Launching the profile endpoint itself keeps `target.host` equal to the
/// profile address, so the original `.rdp` file still opens. A host override
/// such as Connect via this IP supplies a different host and generates a cache
/// file for that address instead.
fn should_open_saved_rdp_profile(path: &Path, connect_host: Option<&str>) -> bool {
    let Some(connect_host) = connect_host else {
        return true;
    };
    let Ok(bytes) = fs::read(path) else {
        return true;
    };
    match parse_rdp_file_bytes(&bytes).host {
        Some(profile_host) => rdp_hosts_equal(&profile_host, connect_host),
        None => false,
    }
}

fn rdp_hosts_equal(left: &str, right: &str) -> bool {
    let left_host = rdp_host_identity(left);
    let right_host = rdp_host_identity(right);
    !left_host.is_empty() && left_host.eq_ignore_ascii_case(&right_host)
}

fn rdp_host_identity(value: &str) -> String {
    split_host_and_port(value)
        .map(|(host, _)| host)
        .unwrap_or_else(|| value.trim().to_string())
}

fn rdp_connect_host(target: &LaunchTarget) -> Option<String> {
    target
        .host
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn linux_rdp_args(program: &str, path: &Path) -> Vec<String> {
    let name = program_basename(program);
    if name.eq_ignore_ascii_case("remmina") {
        vec!["-c".to_string(), path_to_arg(path)]
    } else {
        vec![path_to_arg(path)]
    }
}

fn plan_ssh(
    target: &LaunchTarget,
    settings: &AppSettings,
    os: TargetOs,
) -> Result<LaunchPlan, LaunchError> {
    let destination = ssh_destination(target).ok_or(LaunchError::MissingSshHost)?;
    let preferred = validated_preferred_app(settings.preferred_apps.ssh.as_deref())?;
    let ssh_url = build_ssh_url(&destination, target.username.as_deref(), target.port)?;
    let ssh_args = ssh_cli_args(&destination, target.username.as_deref(), target.port)?;

    match os {
        TargetOs::MacOs => plan_macos_ssh(preferred.as_deref(), &ssh_url, ssh_args),
        TargetOs::Windows => plan_windows_ssh(preferred.as_deref(), &ssh_url, ssh_args),
        TargetOs::Linux => plan_linux_ssh(preferred.as_deref(), &ssh_url, ssh_args),
    }
}

fn ssh_destination(target: &LaunchTarget) -> Option<String> {
    target
        .ssh_alias
        .as_deref()
        .or(target.host.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn ssh_cli_args(
    host: &str,
    username: Option<&str>,
    port: Option<u16>,
) -> Result<Vec<String>, LaunchError> {
    let destination = normalize_ssh_destination(host).ok_or(ProtocolError::InvalidSshHost)?;
    let username = match username {
        Some(value) if !value.is_empty() => {
            Some(normalize_username(value).ok_or(ProtocolError::InvalidSshUsername)?)
        }
        _ => None,
    };
    let mut args = Vec::new();
    if let Some(port) = port {
        crate::protocols::normalize_port(port).ok_or(ProtocolError::InvalidPort)?;
    }
    if let Some(port) = ssh_port_for_cli(port) {
        args.push("-p".to_string());
        args.push(port.to_string());
    }
    let target = match username {
        Some(user) => format!("{user}@{destination}"),
        None => destination,
    };
    args.push(target);
    Ok(args)
}

fn plan_macos_ssh(
    preferred: Option<&str>,
    ssh_url: &str,
    ssh_args: Vec<String>,
) -> Result<LaunchPlan, LaunchError> {
    let Some(app) = preferred else {
        return Ok(LaunchPlan::OpenUri {
            uri: ssh_url.to_string(),
            app: None,
        });
    };
    if macos_ssh_uses_direct_cli(app) {
        let mut args = vec!["-e".to_string(), "ssh".to_string()];
        args.extend(ssh_args);
        return Ok(LaunchPlan::Command {
            program: macos_terminal_program(app),
            args,
            generated_rdp_file: None,
        });
    }
    Ok(LaunchPlan::OpenUri {
        uri: ssh_url.to_string(),
        app: Some(macos_open_app_name(app)),
    })
}

fn macos_ssh_uses_direct_cli(app: &str) -> bool {
    let name = program_basename(app).to_ascii_lowercase();
    name.contains("ghostty")
        || name.contains("wezterm")
        || name.contains("alacritty")
        || name.contains("kitty")
}

fn macos_terminal_program(app: &str) -> String {
    let name = program_basename(app).to_ascii_lowercase();
    if name.contains("ghostty") {
        "ghostty".to_string()
    } else if name.contains("wezterm") {
        "wezterm".to_string()
    } else if name.contains("alacritty") {
        "alacritty".to_string()
    } else if name.contains("kitty") {
        "kitty".to_string()
    } else {
        app.to_string()
    }
}

fn macos_open_app_name(app: &str) -> String {
    let name = program_basename(app).to_ascii_lowercase();
    if name.contains("iterm") {
        "iTerm".to_string()
    } else if name.contains("warp") {
        "Warp".to_string()
    } else if name.contains("terminal") {
        "Terminal".to_string()
    } else {
        app.to_string()
    }
}

fn plan_windows_ssh(
    preferred: Option<&str>,
    ssh_url: &str,
    ssh_args: Vec<String>,
) -> Result<LaunchPlan, LaunchError> {
    let choice = preferred
        .map(|value| value.to_ascii_lowercase())
        .unwrap_or_else(|| {
            if windows_terminal_available() {
                "windows terminal".to_string()
            } else {
                "ssh".to_string()
            }
        });

    if choice.contains("ssh://") || choice == "uri" {
        return Ok(LaunchPlan::OpenUri {
            uri: ssh_url.to_string(),
            app: preferred
                .filter(|value| !value.eq_ignore_ascii_case("uri") && !value.contains("://"))
                .map(ToOwned::to_owned),
        });
    }

    if choice.contains("windows terminal") || choice == "wt" || choice == "wt.exe" {
        let mut args = vec!["new-tab".to_string(), "--".to_string(), "ssh".to_string()];
        args.extend(ssh_args);
        return Ok(LaunchPlan::Command {
            program: find_windows_terminal().unwrap_or_else(|| "wt.exe".to_string()),
            args,
            generated_rdp_file: None,
        });
    }

    if choice == "ssh"
        || choice == "ssh.exe"
        || choice.ends_with("\\ssh.exe")
        || choice.ends_with("/ssh.exe")
    {
        return Ok(LaunchPlan::Command {
            program: "ssh.exe".to_string(),
            args: ssh_args,
            generated_rdp_file: None,
        });
    }

    if let Some(app) = preferred {
        let mut args = vec!["-e".to_string(), "ssh".to_string()];
        args.extend(ssh_args);
        return Ok(LaunchPlan::Command {
            program: app.to_string(),
            args,
            generated_rdp_file: None,
        });
    }

    Ok(LaunchPlan::Command {
        program: "ssh.exe".to_string(),
        args: ssh_args,
        generated_rdp_file: None,
    })
}

fn plan_linux_ssh(
    preferred: Option<&str>,
    ssh_url: &str,
    ssh_args: Vec<String>,
) -> Result<LaunchPlan, LaunchError> {
    let terminal = preferred.map(ToOwned::to_owned).or_else(|| {
        std::env::var("TERMINAL")
            .ok()
            .filter(|value| !value.is_empty())
    });

    let Some(terminal) = terminal else {
        return Ok(LaunchPlan::OpenUri {
            uri: ssh_url.to_string(),
            app: None,
        });
    };

    if terminal.eq_ignore_ascii_case("xdg-open") || terminal.contains("://") {
        return Ok(LaunchPlan::OpenUri {
            uri: ssh_url.to_string(),
            app: if terminal.eq_ignore_ascii_case("xdg-open") {
                None
            } else {
                Some(terminal)
            },
        });
    }

    let name = program_basename(&terminal).to_ascii_lowercase();
    let mut args = if name.contains("gnome-terminal") {
        vec!["--".to_string(), "ssh".to_string()]
    } else {
        vec!["-e".to_string(), "ssh".to_string()]
    };
    args.extend(ssh_args);
    Ok(LaunchPlan::Command {
        program: terminal,
        args,
        generated_rdp_file: None,
    })
}

fn plan_vnc(
    target: &LaunchTarget,
    settings: &AppSettings,
    os: TargetOs,
) -> Result<LaunchPlan, LaunchError> {
    let host = target
        .host
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or(LaunchError::MissingVncHost)?;
    let uri = build_vnc_url(host, target.username.as_deref(), target.port)?;
    let preferred = validated_preferred_app(settings.preferred_apps.vnc.as_deref())?;
    match (os, preferred) {
        (TargetOs::MacOs, Some(app)) if app.to_ascii_lowercase().ends_with(".app") => {
            Ok(LaunchPlan::OpenUri {
                uri,
                app: Some(app),
            })
        }
        (_, Some(app)) => Ok(LaunchPlan::Command {
            program: app,
            args: vec![uri],
            generated_rdp_file: None,
        }),
        (TargetOs::MacOs, None) => Ok(LaunchPlan::OpenUri {
            uri,
            app: Some("Screen Sharing".to_string()),
        }),
        (_, None) => Ok(LaunchPlan::OpenUri { uri, app: None }),
    }
}

fn plan_rustdesk(
    target: &LaunchTarget,
    settings: &AppSettings,
    _os: TargetOs,
) -> Result<LaunchPlan, LaunchError> {
    let launch_target = rustdesk_launch_target(
        target.rustdesk_id.as_deref(),
        target.host.as_deref(),
        target.port,
    )
    .ok_or(LaunchError::MissingRustDeskTarget)?;
    let uri = build_rustdesk_url(&launch_target, settings.rustdesk_uri_style)?;
    let preferred = validated_preferred_app(settings.preferred_apps.rustdesk.as_deref())?;
    if let Some(program) = preferred {
        return Ok(LaunchPlan::Command {
            program,
            args: vec!["--connect".to_string(), launch_target],
            generated_rdp_file: None,
        });
    }
    Ok(LaunchPlan::OpenUri { uri, app: None })
}

fn plan_anydesk(
    target: &LaunchTarget,
    settings: &AppSettings,
    _os: TargetOs,
) -> Result<LaunchPlan, LaunchError> {
    let anydesk_target = target
        .anydesk_id
        .as_deref()
        .and_then(normalize_anydesk_target)
        .ok_or(LaunchError::MissingAnyDeskTarget)?;
    let uri = build_anydesk_url(&anydesk_target)?;
    let preferred = validated_preferred_app(settings.preferred_apps.anydesk.as_deref())?;
    if let Some(program) = preferred {
        return Ok(LaunchPlan::Command {
            program,
            args: vec![anydesk_target],
            generated_rdp_file: None,
        });
    }
    Ok(LaunchPlan::OpenUri { uri, app: None })
}

fn plan_custom_url(
    target: &LaunchTarget,
    settings: &AppSettings,
    _os: TargetOs,
) -> Result<LaunchPlan, LaunchError> {
    let uri = target
        .custom_url
        .as_deref()
        .and_then(normalize_custom_url)
        .ok_or(LaunchError::InvalidCustomUrl)?;
    let preferred = validated_preferred_app(settings.preferred_apps.url.as_deref())?;
    Ok(LaunchPlan::OpenUri {
        uri,
        app: preferred,
    })
}

fn execute_open_uri(uri: &str, app: Option<&str>) -> Result<(), LaunchError> {
    if uri.trim().is_empty() || has_control_char(uri) {
        return Err(LaunchError::InvalidCustomUrl);
    }
    match TargetOs::current() {
        TargetOs::MacOs => {
            let mut args = Vec::new();
            if let Some(app) = app {
                args.push("-a".to_string());
                args.push(app.to_string());
            }
            args.push(uri.to_string());
            spawn_detached("/usr/bin/open", &args)
        }
        TargetOs::Windows => {
            if let Some(app) = app {
                spawn_detached(app, &[uri.to_string()])
            } else {
                spawn_detached("explorer.exe", &[uri.to_string()])
            }
        }
        TargetOs::Linux => {
            if let Some(app) = app {
                spawn_detached(app, &[uri.to_string()])
            } else {
                spawn_detached("xdg-open", &[uri.to_string()])
            }
        }
    }
}

fn execute_open_file(path: &Path, app: Option<&str>) -> Result<(), LaunchError> {
    let path_arg = path_to_arg(path);
    match TargetOs::current() {
        TargetOs::MacOs => {
            let mut args = Vec::new();
            if let Some(app) = app {
                args.push("-a".to_string());
                args.push(app.to_string());
            }
            args.push(path_arg);
            spawn_detached("/usr/bin/open", &args)
        }
        TargetOs::Windows => {
            if let Some(app) = app {
                spawn_detached(app, &[path_arg])
            } else {
                spawn_detached("explorer.exe", &[path_arg])
            }
        }
        TargetOs::Linux => {
            if let Some(app) = app {
                spawn_detached(app, &[path_arg])
            } else {
                spawn_detached("xdg-open", &[path_arg])
            }
        }
    }
}

fn spawn_command(program: &str, args: &[String]) -> Result<(), LaunchError> {
    #[cfg(windows)]
    {
        spawn_with_windows_mode(program, args, windows_spawn_mode_for_program(program))
    }
    #[cfg(not(windows))]
    {
        spawn_detached(program, args)
    }
}

fn spawn_detached(program: &str, args: &[String]) -> Result<(), LaunchError> {
    spawn_with_stdio(program, args, true, None)
}

#[cfg(windows)]
fn spawn_with_windows_mode(
    program: &str,
    args: &[String],
    mode: WindowsSpawnMode,
) -> Result<(), LaunchError> {
    let hide_stdio = matches!(mode, WindowsSpawnMode::Detached);
    spawn_with_stdio(
        program,
        args,
        hide_stdio,
        Some(windows_creation_flags(mode)),
    )
}

fn spawn_with_stdio(
    program: &str,
    args: &[String],
    hide_stdio: bool,
    windows_flags: Option<u32>,
) -> Result<(), LaunchError> {
    if program.trim().is_empty() || has_control_char(program) {
        return Err(LaunchError::MissingProgram);
    }
    if args.iter().any(|arg| has_control_char(arg)) {
        return Err(LaunchError::Spawn(
            "Launch arguments contain control characters.".to_string(),
        ));
    }
    let mut command = Command::new(program);
    command.args(args);
    if hide_stdio {
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if let Some(flags) = windows_flags {
            command.creation_flags(flags);
        } else {
            command.creation_flags(windows_creation_flags(WindowsSpawnMode::Detached));
        }
    }
    #[cfg(not(windows))]
    {
        let _ = windows_flags;
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|err| LaunchError::Spawn(err.to_string()))
}

fn validated_preferred_app(value: Option<&str>) -> Result<Option<String>, LaunchError> {
    let Some(raw) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if has_control_char(raw) || raw.starts_with('-') {
        return Err(LaunchError::InvalidPreferredApp);
    }
    Ok(Some(raw.to_string()))
}

fn windows_terminal_available() -> bool {
    find_windows_terminal().is_some()
}

fn is_windows_console_ssh_client(program: &str) -> bool {
    let file_name = program_file_name(program).to_ascii_lowercase();
    let stem = file_name.strip_suffix(".exe").unwrap_or(&file_name);
    stem == "ssh" || stem == "plink"
}

fn program_file_name(program: &str) -> &str {
    program
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(program)
}

fn program_file_exists(path: &Path) -> bool {
    path.is_file() || path.exists()
}

fn slugify_label(label: &str) -> String {
    let cleaned: String = label
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-');
    let slug = if trimmed.is_empty() {
        "connection"
    } else {
        trimmed
    };
    slug.chars().take(64).collect()
}

fn sha256_hex24(content: &str) -> String {
    let digest = Sha256::digest(content.as_bytes());
    digest
        .iter()
        .take(12)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn set_user_only_permissions(path: &Path) -> Result<(), LaunchError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|err| LaunchError::Cache(err.to_string()))?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

fn path_to_arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn program_basename(program: &str) -> String {
    Path::new(program)
        .file_stem()
        .or_else(|| Path::new(program).file_name())
        .and_then(|name| name.to_str())
        .unwrap_or(program)
        .to_string()
}
