use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use farhop_core::launcher::{
    build_launch_plan, prune_stale_rdp_files, write_cached_rdp_file, LaunchError, LaunchPlan,
    LaunchTarget, MockOsLauncher, OsLauncher, TargetOs, DEFAULT_RDP_CACHE_MAX_AGE,
};
use farhop_core::model::{
    AppSettings, Device, DeviceEndpoint, DeviceSource, OnlineStatus, Protocol, RustDeskUriStyle,
};
use farhop_core::protocols::build_rdp_file_content;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "farhop-launcher-{prefix}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn settings() -> AppSettings {
    AppSettings::default()
}

fn with_app(mut settings: AppSettings, protocol: Protocol, app: &str) -> AppSettings {
    match protocol {
        Protocol::Rdp => settings.preferred_apps.rdp = Some(app.to_string()),
        Protocol::Ssh => settings.preferred_apps.ssh = Some(app.to_string()),
        Protocol::Vnc => settings.preferred_apps.vnc = Some(app.to_string()),
        Protocol::RustDesk => settings.preferred_apps.rustdesk = Some(app.to_string()),
        Protocol::AnyDesk => settings.preferred_apps.anydesk = Some(app.to_string()),
        Protocol::Url => settings.preferred_apps.url = Some(app.to_string()),
    }
    settings
}

fn ssh_target() -> LaunchTarget {
    LaunchTarget {
        label: "lab-jump".to_string(),
        protocol: Protocol::Ssh,
        host: Some("192.0.2.44".to_string()),
        port: Some(2222),
        username: Some("alex".to_string()),
        rdp_file: None,
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: None,
        ssh_alias: Some("lab-jump".to_string()),
    }
}

fn rdp_host_target() -> LaunchTarget {
    LaunchTarget {
        label: "Office PC".to_string(),
        protocol: Protocol::Rdp,
        host: Some("192.0.2.10".to_string()),
        port: Some(3390),
        username: Some("alex".to_string()),
        rdp_file: None,
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: None,
        ssh_alias: None,
    }
}

fn vnc_target() -> LaunchTarget {
    LaunchTarget {
        label: "mac-mini".to_string(),
        protocol: Protocol::Vnc,
        host: Some("workstation.example.test".to_string()),
        port: Some(5901),
        username: Some("alex".to_string()),
        rdp_file: None,
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: None,
        ssh_alias: None,
    }
}

fn rustdesk_target() -> LaunchTarget {
    LaunchTarget {
        label: "gpu-box".to_string(),
        protocol: Protocol::RustDesk,
        host: None,
        port: None,
        username: None,
        rdp_file: None,
        rustdesk_id: Some("123 456 789".to_string()),
        anydesk_id: None,
        custom_url: None,
        ssh_alias: None,
    }
}

fn anydesk_target() -> LaunchTarget {
    LaunchTarget {
        label: "nas".to_string(),
        protocol: Protocol::AnyDesk,
        host: None,
        port: None,
        username: None,
        rdp_file: None,
        rustdesk_id: None,
        anydesk_id: Some("987654321".to_string()),
        custom_url: None,
        ssh_alias: None,
    }
}

fn url_target() -> LaunchTarget {
    LaunchTarget {
        label: "console".to_string(),
        protocol: Protocol::Url,
        host: None,
        port: None,
        username: None,
        rdp_file: None,
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: Some("parsec://peer-lab".to_string()),
        ssh_alias: None,
    }
}

fn plan_for(
    target: &LaunchTarget,
    override_protocol: Option<Protocol>,
    settings: &AppSettings,
    os: TargetOs,
    cache: &Path,
) -> LaunchPlan {
    build_launch_plan(target, override_protocol, settings, os, cache).expect("launch plan")
}

fn command_plan(plan: &LaunchPlan) -> (&str, &[String], Option<&PathBuf>) {
    match plan {
        LaunchPlan::Command {
            program,
            args,
            generated_rdp_file,
        } => (program, args, generated_rdp_file.as_ref()),
        other => panic!("expected command plan, got {other:?}"),
    }
}

fn assert_no_shell(plan: &LaunchPlan) {
    if let LaunchPlan::Command { program, args, .. } = plan {
        let program_name = program.to_ascii_lowercase();
        assert_ne!(program_name, "sh");
        assert_ne!(program_name, "bash");
        assert_ne!(program_name, "cmd");
        assert_ne!(program_name, "cmd.exe");
        assert!(!program_name.contains("powershell"));
        for arg in args {
            let lower = arg.to_ascii_lowercase();
            assert_ne!(lower, "/c");
            assert_ne!(lower, "-command");
        }
    }
}

#[test]
fn target_os_current_matches_cfg() {
    let current = TargetOs::current();
    #[cfg(target_os = "macos")]
    assert_eq!(current, TargetOs::MacOs);
    #[cfg(target_os = "windows")]
    assert_eq!(current, TargetOs::Windows);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    assert_eq!(current, TargetOs::Linux);
}

#[test]
fn from_device_and_endpoint_copies_connection_fields() {
    let device = Device {
        id: "dev-1".to_string(),
        nickname: Some("lab-jump".to_string()),
        display_name: "Lab Jump Host".to_string(),
        os_hint: None,
        default_protocol: Protocol::Ssh,
        pinned: false,
        hidden: false,
        mac_address: None,
        wol_broadcast: None,
        notes: None,
        endpoints: Vec::new(),
        tags: Vec::new(),
        online_status: OnlineStatus::Unknown,
        ip_addresses: Vec::new(),
        created_at: 0,
        updated_at: 0,
    };
    let endpoint = DeviceEndpoint {
        id: "ep-1".to_string(),
        device_id: "dev-1".to_string(),
        protocol: Protocol::Ssh,
        host: Some("192.0.2.44".to_string()),
        port: Some(2222),
        username: Some("alex".to_string()),
        rdp_file_path: None,
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: None,
        ssh_alias: Some("lab-jump".to_string()),
        source: DeviceSource::SshConfig,
        source_key: Some("lab-jump".to_string()),
        is_primary: true,
    };
    let target = LaunchTarget::from_device_and_endpoint(&device, &endpoint);
    assert_eq!(target.label, "lab-jump");
    assert_eq!(target.host.as_deref(), Some("192.0.2.44"));
    assert_eq!(target.ssh_alias.as_deref(), Some("lab-jump"));
    assert_eq!(target.port, Some(2222));
}

#[test]
fn ssh_alias_keeps_alias_for_ssh_and_resolves_hostname_for_other_protocols() {
    let target = ssh_target();
    let ssh = target.resolve_ssh_host_for_non_ssh_protocol(Protocol::Ssh, Some("192.0.2.44"));
    assert_eq!(ssh.ssh_alias.as_deref(), Some("lab-jump"));
    assert_eq!(ssh.port, Some(2222));

    let rdp = target.resolve_ssh_host_for_non_ssh_protocol(Protocol::Rdp, Some("192.0.2.44"));
    assert_eq!(rdp.host.as_deref(), Some("192.0.2.44"));
    assert_eq!(rdp.ssh_alias.as_deref(), Some("lab-jump"));
    assert_eq!(rdp.port, None);

    let cache = TempDir::new("ssh-resolve");
    let ssh_plan = plan_for(&target, None, &settings(), TargetOs::MacOs, &cache.path);
    match ssh_plan {
        LaunchPlan::OpenUri { uri, app } => {
            assert_eq!(uri, "ssh://alex@lab-jump:2222");
            assert_eq!(app, None);
        }
        other => panic!("expected ssh uri, got {other:?}"),
    }

    let rdp_plan = plan_for(
        &target,
        Some(Protocol::Rdp),
        &settings(),
        TargetOs::Windows,
        &cache.path,
    );
    let (program, args, generated) = command_plan(&rdp_plan);
    assert_eq!(program, "mstsc.exe");
    let rdp_path = generated.expect("generated rdp");
    assert_eq!(args, &[rdp_path.to_string_lossy().into_owned()]);
    let content = fs::read_to_string(rdp_path).expect("read generated rdp");
    assert!(content.contains("full address:s:192.0.2.44"));
    assert!(!content.contains("lab-jump"));

    let vnc_plan = plan_for(
        &target,
        Some(Protocol::Vnc),
        &settings(),
        TargetOs::Linux,
        &cache.path,
    );
    match vnc_plan {
        LaunchPlan::OpenUri { uri, .. } => assert_eq!(uri, "vnc://alex@192.0.2.44"),
        other => panic!("expected vnc uri, got {other:?}"),
    }

    let rustdesk_plan = plan_for(
        &target,
        Some(Protocol::RustDesk),
        &settings(),
        TargetOs::MacOs,
        &cache.path,
    );
    match rustdesk_plan {
        LaunchPlan::OpenUri { uri, .. } => {
            assert_eq!(uri, "rustdesk://connection/new/192.0.2.44");
        }
        other => panic!("expected rustdesk uri, got {other:?}"),
    }
}

#[test]
fn cached_rdp_file_is_atomic_hashed_and_reusable() {
    let cache = TempDir::new("rdp-cache");
    let path = write_cached_rdp_file(
        &cache.path,
        "Office PC",
        "192.0.2.10",
        Some(3390),
        Some("alex"),
    )
    .expect("write cache");
    let content = build_rdp_file_content("192.0.2.10", Some(3390), Some("alex")).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), content);
    let filename = path.file_name().unwrap().to_string_lossy();
    assert!(filename.starts_with("office-pc-"));
    assert!(filename.ends_with(".rdp"));
    let digest = filename
        .trim_end_matches(".rdp")
        .rsplit_once('-')
        .unwrap()
        .1;
    assert_eq!(digest.len(), 24);
    assert!(digest.chars().all(|ch| ch.is_ascii_hexdigit()));
    assert!(content.contains("prompt for credentials:i:1"));
    assert!(!content.contains("password"));
    assert!(content.contains("\r\n"));

    let leftovers: Vec<_> = fs::read_dir(&cache.path)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("tmp"))
        .collect();
    assert!(leftovers.is_empty());

    let again = write_cached_rdp_file(
        &cache.path,
        "Office PC",
        "192.0.2.10",
        Some(3390),
        Some("alex"),
    )
    .unwrap();
    assert_eq!(again, path);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}

#[test]
fn prune_stale_rdp_files_removes_old_cache_entries() {
    let cache = TempDir::new("rdp-prune");
    let fresh = write_cached_rdp_file(&cache.path, "fresh", "192.0.2.10", None, None).unwrap();
    let stale = write_cached_rdp_file(&cache.path, "stale", "198.51.100.20", None, None).unwrap();
    let keep_txt = cache.path.join("notes.txt");
    fs::write(&keep_txt, "keep").unwrap();

    let old = SystemTime::now() - Duration::from_secs(31 * 24 * 60 * 60);
    File::options()
        .write(true)
        .open(&stale)
        .unwrap()
        .set_modified(old)
        .unwrap();

    let pruned = prune_stale_rdp_files(&cache.path, DEFAULT_RDP_CACHE_MAX_AGE).unwrap();
    assert_eq!(pruned, 1);
    assert!(fresh.is_file());
    assert!(!stale.exists());
    assert!(keep_txt.is_file());
}

#[test]
fn missing_and_invalid_rdp_profiles_are_rejected() {
    let cache = TempDir::new("rdp-reject");
    let mut target = rdp_host_target();
    target.rdp_file = Some("notes.txt".to_string());
    let invalid =
        build_launch_plan(&target, None, &settings(), TargetOs::Windows, &cache.path).unwrap_err();
    assert!(matches!(invalid, LaunchError::InvalidRdpProfile));

    target.rdp_file = Some(
        cache
            .path
            .join("missing.rdp")
            .to_string_lossy()
            .into_owned(),
    );
    let missing =
        build_launch_plan(&target, None, &settings(), TargetOs::Windows, &cache.path).unwrap_err();
    assert!(matches!(missing, LaunchError::MissingRdpFile(_)));
}

#[test]
fn existing_rdp_profile_is_opened_without_rewriting_cache() {
    let cache = TempDir::new("rdp-existing");
    let profile = cache.path.join("lab-box.rdpw");
    fs::write(&profile, "full address:s:192.0.2.10\r\n").unwrap();
    let mut target = rdp_host_target();
    target.rdp_file = Some(profile.to_string_lossy().into_owned());

    let windows = plan_for(&target, None, &settings(), TargetOs::Windows, &cache.path);
    let (program, args, generated) = command_plan(&windows);
    assert_eq!(program, "mstsc.exe");
    assert_eq!(args, &[profile.to_string_lossy().into_owned()]);
    assert!(generated.is_none());

    let macos = plan_for(&target, None, &settings(), TargetOs::MacOs, &cache.path);
    assert_eq!(
        macos,
        LaunchPlan::OpenFile {
            path: profile.clone(),
            app: Some("Windows App".to_string()),
        }
    );

    let linux = plan_for(&target, None, &settings(), TargetOs::Linux, &cache.path);
    let (program, args, generated) = command_plan(&linux);
    assert_eq!(program, "remmina");
    assert_eq!(
        args,
        &["-c".to_string(), profile.to_string_lossy().into_owned()]
    );
    assert!(generated.is_none());
}

#[test]
fn rdp_plans_cover_all_operating_systems() {
    let cache = TempDir::new("rdp-os");
    let target = rdp_host_target();

    let macos = plan_for(&target, None, &settings(), TargetOs::MacOs, &cache.path);
    match &macos {
        LaunchPlan::OpenFile { path, app } => {
            assert_eq!(app.as_deref(), Some("Windows App"));
            assert!(path.is_file());
            assert!(path
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("office-pc-"));
        }
        other => panic!("expected mac rdp open file, got {other:?}"),
    }
    assert_no_shell(&macos);

    let windows = plan_for(&target, None, &settings(), TargetOs::Windows, &cache.path);
    let (program, args, generated) = command_plan(&windows);
    assert_eq!(program, "mstsc.exe");
    assert_eq!(args.len(), 1);
    assert!(generated.is_some());
    assert_no_shell(&windows);

    let linux = plan_for(&target, None, &settings(), TargetOs::Linux, &cache.path);
    let (program, args, generated) = command_plan(&linux);
    assert_eq!(program, "remmina");
    assert_eq!(args[0], "-c");
    assert!(generated.is_some());
    assert_no_shell(&linux);

    let custom = with_app(settings(), Protocol::Rdp, "C:\\Apps\\rdp-client.exe");
    let windows_custom = plan_for(&target, None, &custom, TargetOs::Windows, &cache.path);
    let (program, _, _) = command_plan(&windows_custom);
    assert_eq!(program, "C:\\Apps\\rdp-client.exe");
}

#[test]
fn ssh_plans_cover_all_operating_systems() {
    let cache = TempDir::new("ssh-os");
    let target = ssh_target();

    let macos_default = plan_for(&target, None, &settings(), TargetOs::MacOs, &cache.path);
    assert_eq!(
        macos_default,
        LaunchPlan::OpenUri {
            uri: "ssh://alex@lab-jump:2222".to_string(),
            app: None,
        }
    );

    let macos_terminal = with_app(settings(), Protocol::Ssh, "Terminal");
    assert_eq!(
        plan_for(&target, None, &macos_terminal, TargetOs::MacOs, &cache.path),
        LaunchPlan::OpenUri {
            uri: "ssh://alex@lab-jump:2222".to_string(),
            app: Some("Terminal".to_string()),
        }
    );

    let macos_iterm = with_app(settings(), Protocol::Ssh, "iTerm2");
    assert_eq!(
        plan_for(&target, None, &macos_iterm, TargetOs::MacOs, &cache.path),
        LaunchPlan::OpenUri {
            uri: "ssh://alex@lab-jump:2222".to_string(),
            app: Some("iTerm".to_string()),
        }
    );

    let macos_warp = with_app(settings(), Protocol::Ssh, "Warp");
    assert_eq!(
        plan_for(&target, None, &macos_warp, TargetOs::MacOs, &cache.path),
        LaunchPlan::OpenUri {
            uri: "ssh://alex@lab-jump:2222".to_string(),
            app: Some("Warp".to_string()),
        }
    );

    for terminal in ["Ghostty", "WezTerm", "Alacritty", "Kitty"] {
        let settings = with_app(settings(), Protocol::Ssh, terminal);
        let plan = plan_for(&target, None, &settings, TargetOs::MacOs, &cache.path);
        let (program, args, generated) = command_plan(&plan);
        assert_eq!(program, terminal.to_ascii_lowercase());
        assert_eq!(
            args,
            &[
                "-e".to_string(),
                "ssh".to_string(),
                "-p".to_string(),
                "2222".to_string(),
                "alex@lab-jump".to_string()
            ]
        );
        assert!(generated.is_none());
        assert_no_shell(&plan);
    }

    let windows_wt = with_app(settings(), Protocol::Ssh, "Windows Terminal");
    let wt_plan = plan_for(&target, None, &windows_wt, TargetOs::Windows, &cache.path);
    assert_eq!(
        wt_plan,
        LaunchPlan::Command {
            program: "wt.exe".to_string(),
            args: vec![
                "new-tab".to_string(),
                "--".to_string(),
                "ssh".to_string(),
                "-p".to_string(),
                "2222".to_string(),
                "alex@lab-jump".to_string()
            ],
            generated_rdp_file: None,
        }
    );

    let windows_ssh = with_app(settings(), Protocol::Ssh, "ssh");
    assert_eq!(
        plan_for(&target, None, &windows_ssh, TargetOs::Windows, &cache.path),
        LaunchPlan::Command {
            program: "ssh.exe".to_string(),
            args: vec![
                "-p".to_string(),
                "2222".to_string(),
                "alex@lab-jump".to_string()
            ],
            generated_rdp_file: None,
        }
    );

    let linux_term = with_app(settings(), Protocol::Ssh, "gnome-terminal");
    assert_eq!(
        plan_for(&target, None, &linux_term, TargetOs::Linux, &cache.path),
        LaunchPlan::Command {
            program: "gnome-terminal".to_string(),
            args: vec![
                "--".to_string(),
                "ssh".to_string(),
                "-p".to_string(),
                "2222".to_string(),
                "alex@lab-jump".to_string()
            ],
            generated_rdp_file: None,
        }
    );

    let linux_xdg = with_app(settings(), Protocol::Ssh, "xdg-open");
    assert_eq!(
        plan_for(&target, None, &linux_xdg, TargetOs::Linux, &cache.path),
        LaunchPlan::OpenUri {
            uri: "ssh://alex@lab-jump:2222".to_string(),
            app: None,
        }
    );
}

#[test]
fn vnc_rustdesk_anydesk_and_url_plans_cover_all_operating_systems() {
    let cache = TempDir::new("uri-os");
    let oses = [TargetOs::MacOs, TargetOs::Windows, TargetOs::Linux];

    for os in oses {
        let vnc = plan_for(&vnc_target(), None, &settings(), os, &cache.path);
        match os {
            TargetOs::MacOs => assert_eq!(
                vnc,
                LaunchPlan::OpenUri {
                    uri: "vnc://alex@workstation.example.test:5901".to_string(),
                    app: Some("Screen Sharing".to_string()),
                }
            ),
            _ => assert_eq!(
                vnc,
                LaunchPlan::OpenUri {
                    uri: "vnc://alex@workstation.example.test:5901".to_string(),
                    app: None,
                }
            ),
        }
        assert_no_shell(&vnc);

        let rustdesk = plan_for(&rustdesk_target(), None, &settings(), os, &cache.path);
        assert_eq!(
            rustdesk,
            LaunchPlan::OpenUri {
                uri: "rustdesk://connection/new/123456789".to_string(),
                app: None,
            }
        );

        let mut direct = settings();
        direct.rustdesk_uri_style = RustDeskUriStyle::Direct;
        assert_eq!(
            plan_for(&rustdesk_target(), None, &direct, os, &cache.path),
            LaunchPlan::OpenUri {
                uri: "rustdesk://123456789".to_string(),
                app: None,
            }
        );

        let anydesk = plan_for(&anydesk_target(), None, &settings(), os, &cache.path);
        assert_eq!(
            anydesk,
            LaunchPlan::OpenUri {
                uri: "anydesk:987654321".to_string(),
                app: None,
            }
        );

        let url = plan_for(&url_target(), None, &settings(), os, &cache.path);
        assert_eq!(
            url,
            LaunchPlan::OpenUri {
                uri: "parsec://peer-lab".to_string(),
                app: None,
            }
        );
    }

    let vnc_app = with_app(settings(), Protocol::Vnc, "tvnviewer");
    assert_eq!(
        plan_for(
            &vnc_target(),
            None,
            &vnc_app,
            TargetOs::Windows,
            &cache.path
        ),
        LaunchPlan::Command {
            program: "tvnviewer".to_string(),
            args: vec!["vnc://alex@workstation.example.test:5901".to_string()],
            generated_rdp_file: None,
        }
    );

    let rustdesk_bin = with_app(settings(), Protocol::RustDesk, "rustdesk");
    assert_eq!(
        plan_for(
            &rustdesk_target(),
            None,
            &rustdesk_bin,
            TargetOs::Linux,
            &cache.path
        ),
        LaunchPlan::Command {
            program: "rustdesk".to_string(),
            args: vec!["--connect".to_string(), "123456789".to_string()],
            generated_rdp_file: None,
        }
    );

    let anydesk_bin = with_app(settings(), Protocol::AnyDesk, "anydesk");
    assert_eq!(
        plan_for(
            &anydesk_target(),
            None,
            &anydesk_bin,
            TargetOs::Linux,
            &cache.path
        ),
        LaunchPlan::Command {
            program: "anydesk".to_string(),
            args: vec!["987654321".to_string()],
            generated_rdp_file: None,
        }
    );
}

#[test]
fn custom_urls_block_unsafe_schemes() {
    let cache = TempDir::new("url-block");
    for blocked in [
        "javascript:alert(1)",
        "data:text/html,hi",
        "vbscript:msgbox",
        "file:///tmp/lab.rdp",
    ] {
        let mut target = url_target();
        target.custom_url = Some(blocked.to_string());
        let err = build_launch_plan(&target, None, &settings(), TargetOs::MacOs, &cache.path)
            .unwrap_err();
        assert!(matches!(err, LaunchError::InvalidCustomUrl));
    }
}

#[test]
fn mock_os_launcher_records_executed_plans() {
    let cache = TempDir::new("mock");
    let plan = plan_for(
        &url_target(),
        None,
        &settings(),
        TargetOs::Linux,
        &cache.path,
    );
    let launcher = MockOsLauncher::new();
    launcher.execute(&plan).unwrap();
    launcher.execute(&plan).unwrap();
    assert_eq!(launcher.executed(), vec![plan.clone(), plan]);
}

#[test]
fn launch_plan_round_trips_through_json() {
    let plan = LaunchPlan::Command {
        program: "mstsc.exe".to_string(),
        args: vec!["C:\\cache\\office-pc.rdp".to_string()],
        generated_rdp_file: Some(PathBuf::from("C:\\cache\\office-pc.rdp")),
    };
    let json = serde_json::to_string(&plan).unwrap();
    let decoded: LaunchPlan = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, plan);
}

#[test]
fn linux_default_ssh_uses_uri_when_no_terminal_is_configured() {
    if std::env::var_os("TERMINAL").is_some() {
        return;
    }
    let cache = TempDir::new("linux-ssh-default");
    let plan = plan_for(
        &ssh_target(),
        None,
        &settings(),
        TargetOs::Linux,
        &cache.path,
    );
    assert_eq!(
        plan,
        LaunchPlan::OpenUri {
            uri: "ssh://alex@lab-jump:2222".to_string(),
            app: None,
        }
    );
}

#[test]
fn windows_default_ssh_uses_terminal_or_openssh() {
    let cache = TempDir::new("windows-ssh-default");
    let plan = plan_for(
        &ssh_target(),
        None,
        &settings(),
        TargetOs::Windows,
        &cache.path,
    );
    match plan {
        LaunchPlan::Command { program, args, .. } if program == "wt.exe" => {
            assert_eq!(
                args,
                vec![
                    "new-tab".to_string(),
                    "--".to_string(),
                    "ssh".to_string(),
                    "-p".to_string(),
                    "2222".to_string(),
                    "alex@lab-jump".to_string()
                ]
            );
        }
        LaunchPlan::Command { program, args, .. } => {
            assert_eq!(program, "ssh.exe");
            assert_eq!(
                args,
                vec![
                    "-p".to_string(),
                    "2222".to_string(),
                    "alex@lab-jump".to_string()
                ]
            );
        }
        other => panic!("expected windows ssh command, got {other:?}"),
    }
}
