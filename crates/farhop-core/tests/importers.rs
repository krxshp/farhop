use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use farhop_core::importers::{
    flatten_ssh_config, parse_ssh_config, read_ssh_config_hosts_from_path, scan_rdp_folder,
    scan_rdp_folders, MAX_SSH_CONFIG_BYTES, MAX_SSH_INCLUDE_DEPTH,
};
use farhop_core::model::{DeviceSource, Protocol};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "farhop-importers-{prefix}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn write(&self, relative: &str, contents: impl AsRef<[u8]>) -> PathBuf {
        let path = self.path.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(&path, contents).expect("write fixture");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn utf16_bytes(text: &str, little_endian: bool) -> Vec<u8> {
    let mut out = if little_endian {
        vec![0xFF, 0xFE]
    } else {
        vec![0xFE, 0xFF]
    };
    for unit in text.encode_utf16() {
        let bytes = if little_endian {
            unit.to_le_bytes()
        } else {
            unit.to_be_bytes()
        };
        out.extend_from_slice(&bytes);
    }
    out
}

fn try_symlink_file(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link).is_ok()
    }
}

fn try_symlink_dir(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(target, link).is_ok()
    }
}

#[test]
fn parse_ssh_config_skips_wildcards_match_blocks_and_comments() {
    let content = "\
# global comment
Host *
  HostName 192.0.2.1
Host workstation !excluded dev-*
  HostName 192.0.2.10
  User alex
  Port 2222
Match host lab
  HostName 192.0.2.99
Host fileserver
  HostName = fileserver.example
  User=\"sam\"
";
    let hosts = parse_ssh_config(content);
    let aliases: Vec<_> = hosts.iter().map(|host| host.alias.as_str()).collect();
    assert_eq!(aliases, vec!["fileserver", "workstation"]);

    let workstation = hosts
        .iter()
        .find(|host| host.alias == "workstation")
        .unwrap();
    assert_eq!(workstation.host, "192.0.2.10");
    assert_eq!(workstation.port, Some(2222));
    assert_eq!(workstation.username.as_deref(), Some("alex"));

    let fileserver = hosts
        .iter()
        .find(|host| host.alias == "fileserver")
        .unwrap();
    assert_eq!(fileserver.host, "fileserver.example");
    assert_eq!(fileserver.username.as_deref(), Some("sam"));
    assert_eq!(fileserver.port, None);
}

#[test]
fn parse_ssh_config_first_match_wins_and_sorts_aliases() {
    let content = "\
Host zeta
  HostName 192.0.2.20
  User first
  Port 22
Host alpha
  HostName 198.51.100.8
Host zeta
  HostName 192.0.2.21
  User second
  Port 2200
";
    let hosts = parse_ssh_config(content);
    assert_eq!(
        hosts
            .iter()
            .map(|host| host.alias.as_str())
            .collect::<Vec<_>>(),
        vec!["alpha", "zeta"]
    );
    let zeta = &hosts[1];
    assert_eq!(zeta.host, "192.0.2.20");
    assert_eq!(zeta.username.as_deref(), Some("first"));
    assert_eq!(zeta.port, Some(22));
}

#[test]
fn parse_ssh_config_uses_alias_when_hostname_missing() {
    let hosts = parse_ssh_config("Host fileserver.example\n  User alex\n");
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0].alias, "fileserver.example");
    assert_eq!(hosts[0].host, "fileserver.example");
}

#[test]
fn missing_ssh_config_returns_empty_list() {
    let temp = TempDir::new("missing-ssh");
    let missing = temp.path().join("config");
    let hosts = read_ssh_config_hosts_from_path(&missing).expect("missing config");
    assert!(hosts.is_empty());
}

#[test]
fn non_ascii_ssh_config_line_does_not_hide_valid_hosts() {
    let temp = TempDir::new("ssh-utf8");
    temp.write(
        "config",
        "\
éééé
Host lab-utf8
  HostName 192.0.2.40
  User alex
",
    );
    let hosts = read_ssh_config_hosts_from_path(&temp.path().join("config"))
        .expect("utf-8 ssh config should parse");
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0].alias, "lab-utf8");
    assert_eq!(hosts[0].host, "192.0.2.40");
    assert_eq!(hosts[0].username.as_deref(), Some("alex"));
}

#[test]
fn flatten_include_globs_quoted_paths_and_nested_includes() {
    let temp = TempDir::new("ssh-include");
    temp.write(
        "config",
        "\
Host base
  HostName 192.0.2.10
Include = config.d/*
Include \"quoted extra\"
Include nested/first
",
    );
    temp.write(
        "config.d/alpha",
        "\
Host alpha
  HostName 198.51.100.10
",
    );
    temp.write(
        "config.d/beta",
        "\
Host beta
  HostName 198.51.100.11
",
    );
    temp.write(
        "quoted extra",
        "\
Host quoted
  HostName 203.0.113.10
",
    );
    temp.write(
        "nested/first",
        "\
Include nested/second
Host nestedone
  HostName 192.0.2.30
",
    );
    temp.write(
        "nested/second",
        "\
Host nestedtwo
  HostName 192.0.2.31
",
    );

    let hosts = read_ssh_config_hosts_from_path(&temp.path().join("config")).unwrap();
    let aliases: Vec<_> = hosts.iter().map(|host| host.alias.as_str()).collect();
    assert_eq!(
        aliases,
        vec!["alpha", "base", "beta", "nestedone", "nestedtwo", "quoted"]
    );
}

#[test]
fn flatten_include_supports_question_mark_globs() {
    let temp = TempDir::new("ssh-qmark");
    temp.write("config", "Include conf?\n");
    temp.write("conf1", "Host one\n  HostName 192.0.2.41\n");
    temp.write("conf2", "Host two\n  HostName 192.0.2.42\n");
    temp.write("conf12", "Host twelve\n  HostName 192.0.2.43\n");

    let hosts = read_ssh_config_hosts_from_path(&temp.path().join("config")).unwrap();
    let aliases: Vec<_> = hosts.iter().map(|host| host.alias.as_str()).collect();
    assert_eq!(aliases, vec!["one", "two"]);
}

#[test]
fn ssh_include_depth_guard_stops_at_limit() {
    let temp = TempDir::new("ssh-depth");
    temp.write(
        "config",
        "Include depth-0\nHost root\n  HostName 192.0.2.50\n",
    );
    for depth in 0..=MAX_SSH_INCLUDE_DEPTH {
        let next = if depth == MAX_SSH_INCLUDE_DEPTH {
            String::new()
        } else {
            format!("Include depth-{}\n", depth + 1)
        };
        temp.write(
            &format!("depth-{depth}"),
            format!(
                "{next}Host host{depth}\n  HostName 192.0.2.{}\n",
                60 + depth
            ),
        );
    }
    temp.write(
        &format!("depth-{}", MAX_SSH_INCLUDE_DEPTH + 1),
        "Host tooDeep\n  HostName 192.0.2.90\n",
    );

    let hosts = read_ssh_config_hosts_from_path(&temp.path().join("config")).unwrap();
    let aliases: Vec<_> = hosts.iter().map(|host| host.alias.clone()).collect();
    assert!(aliases.iter().any(|alias| alias == "root"));
    assert!(aliases.iter().any(|alias| alias == "host0"));
    let last_allowed = format!("host{}", MAX_SSH_INCLUDE_DEPTH - 1);
    assert!(aliases.iter().any(|alias| alias == &last_allowed));
    assert!(!aliases.iter().any(|alias| alias == "tooDeep"));
    let too_deep = format!("host{MAX_SSH_INCLUDE_DEPTH}");
    assert!(!aliases.iter().any(|alias| alias == &too_deep));
}

#[test]
fn ssh_circular_include_does_not_loop() {
    let temp = TempDir::new("ssh-cycle");
    temp.write(
        "config",
        "Include other\nHost cyclea\n  HostName 192.0.2.70\n",
    );
    temp.write(
        "other",
        "Include config\nHost cycleb\n  HostName 192.0.2.71\n",
    );

    let flattened = flatten_ssh_config(&temp.path().join("config"));
    assert!(flattened.contains("cyclea"));
    assert!(flattened.contains("cycleb"));
    let hosts = parse_ssh_config(&flattened);
    assert_eq!(hosts.len(), 2);
}

#[test]
fn ssh_symlink_loop_is_ignored() {
    let temp = TempDir::new("ssh-symlink");
    let config = temp.write(
        "config",
        "Include loop-config\nHost linked\n  HostName 192.0.2.72\n",
    );
    let link = temp.path().join("loop-config");
    if !try_symlink_file(&config, &link) {
        return;
    }

    let hosts = read_ssh_config_hosts_from_path(&config).unwrap();
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0].alias, "linked");
}

#[test]
fn ssh_config_larger_than_one_megabyte_is_skipped() {
    let temp = TempDir::new("ssh-size");
    let mut oversized = String::from("Host huge\n  HostName 192.0.2.80\n");
    oversized.push_str(&"x".repeat(MAX_SSH_CONFIG_BYTES as usize));
    temp.write("config", oversized);
    let hosts = read_ssh_config_hosts_from_path(&temp.path().join("config")).unwrap();
    assert!(hosts.is_empty());

    temp.write(
        "config",
        "Include huge-include\nHost small\n  HostName 192.0.2.81\n",
    );
    let mut include_body = String::from("Host frominclude\n  HostName 192.0.2.82\n");
    include_body.push_str(&"y".repeat(MAX_SSH_CONFIG_BYTES as usize));
    temp.write("huge-include", include_body);
    let hosts = read_ssh_config_hosts_from_path(&temp.path().join("config")).unwrap();
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0].alias, "small");
}

#[test]
fn ssh_host_converts_to_discovery_record_and_endpoint() {
    let hosts = parse_ssh_config("Host labbox\n  HostName 192.0.2.15\n  User alex\n  Port 2222\n");
    let record = hosts[0].to_discovery_record();
    assert_eq!(record.source, DeviceSource::SshConfig);
    assert_eq!(record.source_key, "labbox");
    assert_eq!(record.hostname.as_deref(), Some("192.0.2.15"));
    assert_eq!(record.ip_addresses, vec!["192.0.2.15".to_string()]);
    assert_eq!(record.ports, vec![2222]);
    assert_eq!(record.username.as_deref(), Some("alex"));

    let endpoint = hosts[0].to_device_endpoint();
    assert_eq!(endpoint.protocol, Protocol::Ssh);
    assert_eq!(endpoint.source, DeviceSource::SshConfig);
    assert_eq!(endpoint.ssh_alias.as_deref(), Some("labbox"));
    assert_eq!(endpoint.host.as_deref(), Some("192.0.2.15"));
    assert_eq!(endpoint.username.as_deref(), Some("alex"));
}

#[test]
fn scan_rdp_folder_reads_utf8_and_utf16_profiles() {
    let temp = TempDir::new("rdp-encodings");
    temp.write(
        "office.rdp",
        "full address:s:workstation.example:3390\r\nusername:s:alex\r\n",
    );
    temp.write(
        "lab.rdpw",
        utf16_bytes("full address:s:192.0.2.50\r\nserver port:i:3391\r\n", true),
    );
    temp.write(
        "GPU.RDP",
        utf16_bytes("full address:s:100.64.0.10\r\nusername:s:sam\r\n", false),
    );
    temp.write("notes.txt", "ignore me");

    let result = scan_rdp_folder(temp.path(), false);
    assert!(result.errors.is_empty());
    let names: Vec<_> = result
        .profiles
        .iter()
        .map(|profile| profile.name.as_str())
        .collect();
    assert_eq!(names, vec!["GPU", "lab", "office"]);

    let office = result
        .profiles
        .iter()
        .find(|profile| profile.name == "office")
        .unwrap();
    assert_eq!(office.host.as_deref(), Some("workstation.example"));
    assert_eq!(office.port, Some(3390));
    assert_eq!(office.username.as_deref(), Some("alex"));

    let lab = result
        .profiles
        .iter()
        .find(|profile| profile.name == "lab")
        .unwrap();
    assert_eq!(lab.host.as_deref(), Some("192.0.2.50"));
    assert_eq!(lab.port, Some(3391));

    let gpu = result
        .profiles
        .iter()
        .find(|profile| profile.name == "GPU")
        .unwrap();
    assert_eq!(gpu.host.as_deref(), Some("100.64.0.10"));
    assert_eq!(gpu.username.as_deref(), Some("sam"));
}

#[test]
fn scan_rdp_folder_lists_malformed_profiles() {
    let temp = TempDir::new("rdp-malformed");
    temp.write("good.rdp", "full address:s:192.0.2.60\r\n");
    temp.write("broken.rdp", [0x80, 0x81, 0x82, 0xFF]);

    let result = scan_rdp_folder(temp.path(), false);
    assert!(result.errors.is_empty());
    let names: Vec<_> = result
        .profiles
        .iter()
        .map(|profile| profile.name.as_str())
        .collect();
    assert_eq!(names, vec!["broken", "good"]);
    let broken = result
        .profiles
        .iter()
        .find(|profile| profile.name == "broken")
        .unwrap();
    assert_eq!(broken.host, None);
}

#[test]
fn scan_rdp_folder_respects_recursive_flag() {
    let temp = TempDir::new("rdp-recursive");
    temp.write("top.rdp", "full address:s:192.0.2.61\r\n");
    temp.write("nested/deep.rdp", "full address:s:192.0.2.62\r\n");

    let flat = scan_rdp_folder(temp.path(), false);
    assert_eq!(
        flat.profiles
            .iter()
            .map(|profile| profile.name.as_str())
            .collect::<Vec<_>>(),
        vec!["top"]
    );

    let recursive = scan_rdp_folder(temp.path(), true);
    assert_eq!(
        recursive
            .profiles
            .iter()
            .map(|profile| profile.name.as_str())
            .collect::<Vec<_>>(),
        vec!["deep", "top"]
    );
}

#[test]
fn scan_rdp_folders_isolates_bad_folders_and_sorts_by_name() {
    let good = TempDir::new("rdp-good");
    good.write("zeta.rdp", "full address:s:192.0.2.63\r\n");
    good.write("alpha.rdp", "full address:s:198.51.100.20\r\n");
    let missing = good.path().join("does-not-exist");

    let result = scan_rdp_folders(&[missing.clone(), good.path().to_path_buf()], false);
    assert_eq!(result.errors.len(), 1);
    assert_eq!(result.errors[0].folder, missing);
    assert_eq!(
        result
            .profiles
            .iter()
            .map(|profile| profile.name.as_str())
            .collect::<Vec<_>>(),
        vec!["alpha", "zeta"]
    );
}

#[test]
fn scan_rdp_folder_expands_home_prefix() {
    let result = scan_rdp_folder("~/farhop-missing-rdp-folder-for-test", false);
    assert_eq!(result.errors.len(), 1);
    let expanded = result.errors[0].folder.to_string_lossy();
    assert!(!expanded.starts_with('~'));
    assert!(expanded.contains("farhop-missing-rdp-folder-for-test"));
}

#[test]
fn rdp_profile_converts_to_discovery_record_and_endpoint() {
    let temp = TempDir::new("rdp-convert");
    let path = temp.write(
        "office.rdp",
        "full address:s:192.0.2.64\r\nusername:s:alex\r\n",
    );
    let result = scan_rdp_folder(temp.path(), false);
    let profile = &result.profiles[0];
    let record = profile.to_discovery_record();
    assert_eq!(record.source, DeviceSource::RdpFile);
    assert_eq!(record.hostname.as_deref(), Some("192.0.2.64"));
    assert_eq!(record.username.as_deref(), Some("alex"));

    let endpoint = profile.to_device_endpoint();
    assert_eq!(endpoint.protocol, Protocol::Rdp);
    assert_eq!(endpoint.source, DeviceSource::RdpFile);
    assert_eq!(endpoint.username.as_deref(), Some("alex"));
    assert_eq!(
        endpoint.rdp_file_path.as_deref(),
        Some(path.to_string_lossy().as_ref())
    );
}

#[test]
fn recursive_rdp_scan_skips_directory_symlink_loops() {
    let temp = TempDir::new("rdp-symlink");
    temp.write("root.rdp", "full address:s:192.0.2.65\r\n");
    temp.write("nested/inner.rdp", "full address:s:192.0.2.66\r\n");
    let link = temp.path().join("nested").join("loop");
    if !try_symlink_dir(temp.path(), &link) {
        let result = scan_rdp_folder(temp.path(), true);
        assert_eq!(result.profiles.len(), 2);
        return;
    }

    let result = scan_rdp_folder(temp.path(), true);
    let names: Vec<_> = result
        .profiles
        .iter()
        .map(|profile| profile.name.as_str())
        .collect();
    assert_eq!(names, vec!["inner", "root"]);
}
