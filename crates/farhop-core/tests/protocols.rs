use farhop_core::model::{Protocol, RustDeskUriStyle};
use farhop_core::protocols::{
    build_anydesk_url, build_rdp_file_content, build_rustdesk_url, build_ssh_command,
    build_ssh_url, build_vnc_url, custom_url_has_embedded_secret_warning, detect_direct_query,
    format_host_for_authority, has_control_char, is_rdp_profile_path, is_valid_host,
    normalize_anydesk_target, normalize_custom_url, normalize_host, normalize_mac_address,
    normalize_nickname, normalize_port, normalize_protocol, normalize_rdp_profile_path,
    normalize_rustdesk_target, normalize_ssh_destination, normalize_tag, normalize_username,
    parse_rdp_file_bytes, protocol_label, rustdesk_launch_target, split_host_and_port,
    ssh_port_for_cli, ProtocolError,
};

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

#[test]
fn control_characters_are_detected() {
    assert!(!has_control_char("workstation.local"));
    assert!(has_control_char("host\nname"));
    assert!(has_control_char("host\u{0000}"));
    assert!(has_control_char("host\u{007f}"));
}

#[test]
fn protocol_aliases_and_labels() {
    assert_eq!(normalize_protocol(" RDP "), Some(Protocol::Rdp));
    assert_eq!(normalize_protocol("windows"), Some(Protocol::Rdp));
    assert_eq!(normalize_protocol("mstsc"), Some(Protocol::Rdp));
    assert_eq!(normalize_protocol("rd"), Some(Protocol::RustDesk));
    assert_eq!(normalize_protocol("RustDesk"), Some(Protocol::RustDesk));
    assert_eq!(normalize_protocol("ad"), Some(Protocol::AnyDesk));
    assert_eq!(normalize_protocol("ssh"), Some(Protocol::Ssh));
    assert_eq!(normalize_protocol("screen"), Some(Protocol::Vnc));
    assert_eq!(normalize_protocol("screensharing"), Some(Protocol::Vnc));
    assert_eq!(normalize_protocol("custom"), Some(Protocol::Url));
    assert_eq!(normalize_protocol("url"), Some(Protocol::Url));
    assert_eq!(normalize_protocol("ftp"), None);
    assert_eq!(normalize_protocol("  "), None);

    assert_eq!(protocol_label(Protocol::Rdp), "RDP");
    assert_eq!(protocol_label(Protocol::Ssh), "SSH");
    assert_eq!(protocol_label(Protocol::Vnc), "VNC");
    assert_eq!(protocol_label(Protocol::RustDesk), "RustDesk");
    assert_eq!(protocol_label(Protocol::AnyDesk), "AnyDesk");
    assert_eq!(protocol_label(Protocol::Url), "URL");
}

#[test]
fn ports_accept_only_1_to_65535() {
    assert_eq!(normalize_port("1"), Some(1));
    assert_eq!(normalize_port(" 3390 "), Some(3390));
    assert_eq!(normalize_port("65535"), Some(65535));
    assert_eq!(normalize_port(22u16), Some(22));
    assert_eq!(normalize_port(0u16), None);
    assert_eq!(normalize_port("0"), None);
    assert_eq!(normalize_port("65536"), None);
    assert_eq!(normalize_port("03389"), Some(3389));
    assert_eq!(normalize_port("12a"), None);
    assert_eq!(normalize_port(""), None);
    assert_eq!(normalize_port(65536u32), None);
}

#[test]
fn usernames_trim_and_reject_control_chars() {
    assert_eq!(normalize_username("  alex  ").as_deref(), Some("alex"));
    assert_eq!(
        normalize_username("alex user").as_deref(),
        Some("alex user")
    );
    assert_eq!(
        normalize_username(&"a".repeat(64)).as_deref(),
        Some("a".repeat(64).as_str())
    );
    assert_eq!(normalize_username(&"a".repeat(65)), None);
    assert_eq!(normalize_username(""), None);
    assert_eq!(normalize_username("al\nex"), None);
}

#[test]
fn nicknames_and_tags_normalize() {
    assert_eq!(
        normalize_nickname("  Lab   Box ").as_deref(),
        Some("lab box")
    );
    assert_eq!(
        normalize_nickname("lab-box_1.example:rdp").as_deref(),
        Some("lab-box_1.example:rdp")
    );
    assert_eq!(normalize_nickname("-lab"), None);
    assert_eq!(normalize_nickname("lab/box"), None);
    assert_eq!(
        normalize_nickname(&"a".repeat(40)).map(|v| v.len()),
        Some(40)
    );
    assert_eq!(normalize_nickname(&"a".repeat(41)), None);

    assert_eq!(normalize_tag("  Home   Lab ").as_deref(), Some("Home Lab"));
    assert_eq!(normalize_tag(&"t".repeat(24)).map(|v| v.len()), Some(24));
    assert_eq!(normalize_tag(&"t".repeat(25)), None);
    assert_eq!(normalize_tag("bad\u{0007}tag"), None);
}

#[test]
fn hosts_cover_ipv4_ipv6_and_dns() {
    assert_eq!(
        split_host_and_port("192.0.2.50"),
        Some(("192.0.2.50".to_string(), None))
    );
    assert_eq!(
        split_host_and_port("100.64.0.10:3389"),
        Some(("100.64.0.10".to_string(), Some(3389)))
    );
    assert_eq!(
        split_host_and_port("[2001:db8::1]"),
        Some(("2001:db8::1".to_string(), None))
    );
    assert_eq!(
        split_host_and_port("[2001:db8::1]:3389"),
        Some(("2001:db8::1".to_string(), Some(3389)))
    );
    assert_eq!(
        split_host_and_port("2001:db8::1"),
        Some(("2001:db8::1".to_string(), None))
    );
    assert_eq!(
        split_host_and_port("workstation.local:3390"),
        Some(("workstation.local".to_string(), Some(3390)))
    );
    assert!(is_valid_host("lab-box.example.test"));
    assert_eq!(
        normalize_host("  workstation.local  ").as_deref(),
        Some("workstation.local")
    );

    assert_eq!(split_host_and_port("-workstation.local"), None);
    assert_eq!(split_host_and_port("workstation.local."), None);
    assert_eq!(split_host_and_port("work station"), None);
    assert_eq!(split_host_and_port("workstation.local:0"), None);
    assert_eq!(split_host_and_port("workstation.local:65536"), None);
    assert_eq!(split_host_and_port("999.0.2.50"), None);
    assert_eq!(split_host_and_port("[not-an-ip]"), None);
    assert_eq!(split_host_and_port("host\nname"), None);

    let long_label = "a".repeat(63);
    assert!(is_valid_host(&format!("{long_label}.example.test")));
    let too_long_label = "a".repeat(64);
    assert!(!is_valid_host(&format!("{too_long_label}.example.test")));
}

#[test]
fn ssh_destinations_allow_aliases_and_block_injection() {
    assert_eq!(
        normalize_ssh_destination("lab_box").as_deref(),
        Some("lab_box")
    );
    assert_eq!(
        normalize_ssh_destination("workstation.local:2222").as_deref(),
        Some("workstation.local:2222")
    );
    assert_eq!(normalize_ssh_destination("-oProxyCommand=calc"), None);
    assert_eq!(normalize_ssh_destination("lab..box"), None);
    assert_eq!(normalize_ssh_destination("lab box"), None);
    assert_eq!(normalize_ssh_destination(".lab"), None);
}

#[test]
fn rustdesk_and_anydesk_targets() {
    assert_eq!(
        normalize_rustdesk_target("123 456 789").as_deref(),
        Some("123456789")
    );
    assert_eq!(
        normalize_rustdesk_target("192.0.2.50").as_deref(),
        Some("192.0.2.50")
    );
    assert_eq!(normalize_rustdesk_target("12345"), None);
    assert_eq!(
        normalize_anydesk_target("987 654 321").as_deref(),
        Some("987654321")
    );
    assert_eq!(
        normalize_anydesk_target("lab-pc@ad").as_deref(),
        Some("lab-pc@ad")
    );
    assert_eq!(normalize_anydesk_target("192.0.2.50"), None);
    assert_eq!(normalize_anydesk_target("bad alias@ad"), None);
}

#[test]
fn rdp_profile_paths_require_safe_extensions() {
    assert!(is_rdp_profile_path("C:\\Profiles\\lab-box.rdp"));
    assert!(is_rdp_profile_path("/profiles/lab-box.RDPW"));
    assert_eq!(
        normalize_rdp_profile_path("  lab-box.rdp  ").as_deref(),
        Some("lab-box.rdp")
    );
    assert!(!is_rdp_profile_path("lab-box.txt"));
    assert!(!is_rdp_profile_path("lab\nbox.rdp"));
    assert_eq!(normalize_rdp_profile_path("notes.md"), None);
}

#[test]
fn custom_urls_block_unsafe_schemes() {
    assert_eq!(
        normalize_custom_url("parsec://peer-lab").as_deref(),
        Some("parsec://peer-lab")
    );
    assert_eq!(
        normalize_custom_url("https://console.example.test").as_deref(),
        Some("https://console.example.test")
    );
    assert_eq!(normalize_custom_url("javascript:alert(1)"), None);
    assert_eq!(normalize_custom_url("JavaScript:alert(1)"), None);
    assert_eq!(normalize_custom_url("data:text/html,hi"), None);
    assert_eq!(normalize_custom_url("vbscript:msgbox"), None);
    assert_eq!(normalize_custom_url("file:///tmp/lab.rdp"), None);
    assert_eq!(normalize_custom_url("https://example.test/a b"), None);
}

#[test]
fn custom_url_secret_warning_detects_userinfo_and_query_tokens() {
    assert!(custom_url_has_embedded_secret_warning(
        "https://alex:secret@console.example.test"
    ));
    assert!(custom_url_has_embedded_secret_warning(
        "https://console.example.test/?password=hidden"
    ));
    assert!(custom_url_has_embedded_secret_warning(
        "parsec://peer?token=abc"
    ));
    assert!(custom_url_has_embedded_secret_warning(
        "https://console.example.test/?apiKey=abc"
    ));
    assert!(!custom_url_has_embedded_secret_warning(
        "https://alex@console.example.test"
    ));
    assert!(!custom_url_has_embedded_secret_warning(
        "https://console.example.test/path"
    ));
}

#[test]
fn mac_addresses_normalize_to_uppercase_colons() {
    assert_eq!(
        normalize_mac_address("aa:bb:cc:dd:ee:ff").as_deref(),
        Some("AA:BB:CC:DD:EE:FF")
    );
    assert_eq!(
        normalize_mac_address("AA-BB-CC-DD-EE-FF").as_deref(),
        Some("AA:BB:CC:DD:EE:FF")
    );
    assert_eq!(
        normalize_mac_address("aabbccddeeff").as_deref(),
        Some("AA:BB:CC:DD:EE:FF")
    );
    assert_eq!(normalize_mac_address("aa:bb:cc:dd:ee"), None);
    assert_eq!(normalize_mac_address("gg:bb:cc:dd:ee:ff"), None);
}

#[test]
fn authority_formatting_brackets_ipv6() {
    assert_eq!(
        format_host_for_authority("workstation.local", Some(3390)),
        "workstation.local:3390"
    );
    assert_eq!(
        format_host_for_authority("2001:db8::1", Some(5900)),
        "[2001:db8::1]:5900"
    );
    assert_eq!(
        format_host_for_authority("[2001:db8::1]:5900", None),
        "[2001:db8::1]:5900"
    );
}

#[test]
fn uri_builders_cover_native_clients() {
    assert_eq!(
        build_rustdesk_url("123456789", RustDeskUriStyle::ConnectionNew).unwrap(),
        "rustdesk://connection/new/123456789"
    );
    assert_eq!(
        build_rustdesk_url("123456789", RustDeskUriStyle::Direct).unwrap(),
        "rustdesk://123456789"
    );
    assert_eq!(
        build_rustdesk_url("not a target", RustDeskUriStyle::Direct).unwrap_err(),
        ProtocolError::InvalidRustDeskTarget
    );
    assert_eq!(build_anydesk_url("lab-pc@ad").unwrap(), "anydesk:lab-pc@ad");
    assert_eq!(
        rustdesk_launch_target(None, Some("2001:db8::1"), Some(21118)).as_deref(),
        Some("[2001:db8::1]:21118")
    );

    assert_eq!(
        build_ssh_url("lab_box", Some("alex user"), Some(2222)).unwrap(),
        "ssh://alex%20user@lab_box:2222"
    );
    assert_eq!(
        build_ssh_command("workstation.local", Some("alex"), Some(2222)).unwrap(),
        "ssh -p 2222 alex@workstation.local"
    );
    assert_eq!(
        build_ssh_command("lab-jump", Some("alex"), None).unwrap(),
        "ssh alex@lab-jump"
    );
    assert_eq!(
        build_ssh_command("lab-jump", Some("alex"), Some(22)).unwrap(),
        "ssh alex@lab-jump"
    );
    assert_eq!(
        build_ssh_url("lab-jump", Some("alex"), Some(22)).unwrap(),
        "ssh://alex@lab-jump"
    );
    assert_eq!(ssh_port_for_cli(Some(22)), None);
    assert_eq!(ssh_port_for_cli(Some(2222)), Some(2222));
    assert_eq!(ssh_port_for_cli(None), None);
    assert_eq!(
        build_ssh_command("workstation.local", None, None).unwrap(),
        "ssh workstation.local"
    );
    assert_eq!(
        build_ssh_command("workstation.local", Some("alex user"), None).unwrap_err(),
        ProtocolError::UnsafeSshUsername
    );
    assert_eq!(
        build_vnc_url("2001:db8::1", Some("alex"), Some(5901)).unwrap(),
        "vnc://alex@[2001:db8::1]:5901"
    );
}

#[test]
fn rdp_builder_uses_crlf_and_never_writes_passwords() {
    let content = build_rdp_file_content("2001:db8::1", Some(3390), Some("alex")).unwrap();
    assert_eq!(
        content,
        "full address:s:[2001:db8::1]:3390\r\nusername:s:alex\r\nprompt for credentials:i:1\r\naudiomode:i:0\r\nredirectclipboard:i:1\r\n"
    );
    assert!(!content.to_ascii_lowercase().contains("password"));
    assert!(build_rdp_file_content("-bad", None, None).is_err());
    assert!(build_rdp_file_content("workstation.local", Some(0), None).is_err());
}

#[test]
fn rdp_parser_reads_utf8_and_utf16() {
    let utf8 = "full address:s:workstation.local:3390\r\nusername:s:alex\r\nserver port:i:3389\r\n";
    let parsed = parse_rdp_file_bytes(utf8.as_bytes());
    assert_eq!(parsed.host.as_deref(), Some("workstation.local"));
    assert_eq!(parsed.port, Some(3390));
    assert_eq!(parsed.username.as_deref(), Some("alex"));

    let mut utf8_bom = vec![0xEF, 0xBB, 0xBF];
    utf8_bom.extend_from_slice(b"full address:s:192.0.2.50\r\nserver port:i:3391\r\n");
    let parsed_bom = parse_rdp_file_bytes(&utf8_bom);
    assert_eq!(parsed_bom.host.as_deref(), Some("192.0.2.50"));
    assert_eq!(parsed_bom.port, Some(3391));

    let le = utf16_bytes(
        "FULL ADDRESS:S:[2001:db8::1]:3390\r\nUSERNAME:S:alex\r\n",
        true,
    );
    let parsed_le = parse_rdp_file_bytes(&le);
    assert_eq!(parsed_le.host.as_deref(), Some("2001:db8::1"));
    assert_eq!(parsed_le.port, Some(3390));
    assert_eq!(parsed_le.username.as_deref(), Some("alex"));

    let be = utf16_bytes(
        "full address:s:100.64.0.10\r\nserver port:i:3392\r\n",
        false,
    );
    let parsed_be = parse_rdp_file_bytes(&be);
    assert_eq!(parsed_be.host.as_deref(), Some("100.64.0.10"));
    assert_eq!(parsed_be.port, Some(3392));
}

#[test]
fn direct_query_preserves_raycast_precedence() {
    let phone = detect_direct_query("tel:15555550100", None).unwrap();
    assert_eq!(phone.protocol, Protocol::Url);
    assert_eq!(phone.custom_url.as_deref(), Some("tel:15555550100"));

    let rustdesk = detect_direct_query("rustdesk://connection/new/123456789", None).unwrap();
    assert_eq!(rustdesk.protocol, Protocol::RustDesk);
    assert_eq!(rustdesk.rustdesk_id.as_deref(), Some("123456789"));

    let anydesk = detect_direct_query("anydesk:lab-pc@ad", None).unwrap();
    assert_eq!(anydesk.protocol, Protocol::AnyDesk);
    assert_eq!(anydesk.anydesk_id.as_deref(), Some("lab-pc@ad"));

    let ssh = detect_direct_query("ssh://alex@workstation.local:2222", None).unwrap();
    assert_eq!(ssh.protocol, Protocol::Ssh);
    assert_eq!(ssh.host.as_deref(), Some("workstation.local"));
    assert_eq!(ssh.port, Some(2222));
    assert_eq!(ssh.username.as_deref(), Some("alex"));
    assert_eq!(ssh.label, "alex@workstation.local");

    let vnc = detect_direct_query("vnc://[2001:db8::1]:5900", None).unwrap();
    assert_eq!(vnc.protocol, Protocol::Vnc);
    assert_eq!(vnc.host.as_deref(), Some("2001:db8::1"));
    assert_eq!(vnc.port, Some(5900));

    let rdp = detect_direct_query("rdp://192.0.2.10", None).unwrap();
    assert_eq!(rdp.protocol, Protocol::Rdp);
    assert_eq!(rdp.host.as_deref(), Some("192.0.2.10"));
    assert_eq!(rdp.port, None);
    assert_eq!(rdp.username, None);
    assert!(rdp.custom_url.is_none());

    let rdp_user = detect_direct_query("rdp://alex@192.0.2.10", None).unwrap();
    assert_eq!(rdp_user.protocol, Protocol::Rdp);
    assert_eq!(rdp_user.host.as_deref(), Some("192.0.2.10"));
    assert_eq!(rdp_user.username.as_deref(), Some("alex"));
    assert_eq!(rdp_user.label, "alex@192.0.2.10");

    let rdp_port = detect_direct_query("rdp://192.0.2.10:3389", None).unwrap();
    assert_eq!(rdp_port.protocol, Protocol::Rdp);
    assert_eq!(rdp_port.host.as_deref(), Some("192.0.2.10"));
    assert_eq!(rdp_port.port, Some(3389));

    let rdp_full = detect_direct_query("rdp://alex@192.0.2.10:3390", None).unwrap();
    assert_eq!(rdp_full.protocol, Protocol::Rdp);
    assert_eq!(rdp_full.host.as_deref(), Some("192.0.2.10"));
    assert_eq!(rdp_full.port, Some(3390));
    assert_eq!(rdp_full.username.as_deref(), Some("alex"));
    assert!(rdp_full.custom_url.is_none());

    let user_host = detect_direct_query("alex@192.0.2.50:2222", None).unwrap();
    assert_eq!(user_host.protocol, Protocol::Ssh);
    assert_eq!(user_host.username.as_deref(), Some("alex"));
    assert_eq!(user_host.port, Some(2222));

    assert!(detect_direct_query("workstation.local:3390", None).is_none());
    let host_port = detect_direct_query("workstation.local:3390", Some(Protocol::Rdp)).unwrap();
    assert_eq!(host_port.protocol, Protocol::Rdp);
    assert_eq!(host_port.host.as_deref(), Some("workstation.local"));
    assert_eq!(host_port.port, Some(3390));

    assert!(detect_direct_query("workstation.local:99999", Some(Protocol::Rdp)).is_none());
    assert!(detect_direct_query("javascript:alert(1)", None).is_none());
    assert!(detect_direct_query("data:text/html,hi", None).is_none());
    assert!(detect_direct_query("vbscript:msgbox", None).is_none());
    assert!(detect_direct_query("file:///tmp/lab.rdp", None).is_none());
    assert!(detect_direct_query("rdp://", None).is_none());
    assert!(detect_direct_query("-workstation.local", Some(Protocol::Ssh)).is_none());
    assert!(detect_direct_query("work\nstation.local", Some(Protocol::Ssh)).is_none());

    let custom = detect_direct_query("parsec://peer-lab", None).unwrap();
    assert_eq!(custom.protocol, Protocol::Url);
    assert_eq!(custom.custom_url.as_deref(), Some("parsec://peer-lab"));

    let overridden = detect_direct_query("123456789", Some(Protocol::RustDesk)).unwrap();
    assert_eq!(overridden.rustdesk_id.as_deref(), Some("123456789"));
    let anydesk_override = detect_direct_query("lab-pc@ad", Some(Protocol::AnyDesk)).unwrap();
    assert_eq!(anydesk_override.anydesk_id.as_deref(), Some("lab-pc@ad"));

    assert!(detect_direct_query("😀workstation.local", Some(Protocol::Ssh)).is_none());
    let sms = detect_direct_query("sms:15555550100", None).unwrap();
    assert_eq!(sms.protocol, Protocol::Url);
}
