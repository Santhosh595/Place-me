//! RED first: parser contract for the phone_setup probes.
//! These tests define the shapes Task 1 must satisfy; they fail to compile
//! until `phone_setup` exists — that compile failure IS the red step.

use place_me_api::phone_setup::{
    frontend_port, parse_login_url, parse_serve_status, parse_serve_status_for, parse_status_json,
    read_persisted_origin, write_persisted_origin,
};

// Fixture hostnames are invented example values (example-PC / tailXXXX),
// not any real machine: the parsers only care about shape.
const STATUS_JSON: &str = r#"{
  "Version": "1.106.4-t88274021a-g0d21e28df",
  "Self": {
    "ID": "nExample0000000000",
    "HostName": "example-PC",
    "DNSName": "example-pc.tailXXXX.ts.net.",
    "TailscaleIPs": ["100.101.102.103"]
  },
  "MagicDNSSuffix": "tailXXXX.ts.net"
}"#;

const SERVE_TEXT: &str =
    "https://example-pc.tailXXXX.ts.net (tailnet only)\n|-- / proxy http://127.0.0.1:3000\n";

const SERVE_JSON: &str = r#"{
  "TCP": { "443": { "HTTPS": true } },
  "Web": {
    "example-pc.tailXXXX.ts.net:443": {
      "Handlers": { "/": { "Proxy": "http://127.0.0.1:3000" } }
    }
  }
}"#;

#[test]
fn parses_status_json_real_shape() {
    let (dns, suffix) = parse_status_json(STATUS_JSON).expect("parses");
    assert_eq!(dns, "example-pc.tailXXXX.ts.net");
    assert_eq!(suffix, "tailXXXX.ts.net");
}

#[test]
fn status_json_garbage_is_none() {
    assert!(parse_status_json("not json").is_none());
    assert!(parse_status_json(r#"{"Self":{}}"#).is_none());
    assert!(parse_status_json("").is_none());
}

#[test]
fn parses_serve_status_text_and_json() {
    assert_eq!(parse_serve_status(SERVE_TEXT), Some(3000));
    assert_eq!(parse_serve_status(SERVE_JSON), Some(3000));
}

#[test]
fn serve_status_absent_or_wrong_port() {
    assert_eq!(parse_serve_status("No serve config\n"), None);
    let wrong = SERVE_TEXT.replace("3000", "4100");
    assert_eq!(parse_serve_status(&wrong), Some(4100));
}

#[test]
fn parses_login_url_from_log_tail() {
    let log =
        "garbage\nTo authenticate, visit:\n\n\thttps://login.tailscale.com/a/gbe33e588a396348e\n";
    assert_eq!(
        parse_login_url(log).as_deref(),
        Some("https://login.tailscale.com/a/gbe33e588a396348e")
    );
    assert!(parse_login_url("no url here").is_none());
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "pm-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("time after epoch")
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn frontend_port_prefers_run_ports_file() {
    let dir = temp_dir("phone-test");
    std::fs::write(
        dir.join("run.ports"),
        "BACKEND_PORT=4000\nFRONTEND_PORT=3107\n",
    )
    .expect("run.ports");
    assert_eq!(frontend_port(Some(&dir)), Some(3107));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn persisted_origin_round_trips_and_clears() {
    let dir = temp_dir("origin-test");
    write_persisted_origin(&dir, Some("https://pc.example.ts.net")).expect("write");
    assert_eq!(
        read_persisted_origin(&dir).as_deref(),
        Some("https://pc.example.ts.net")
    );
    assert!(!dir.join("public-origin.json.tmp").exists());
    write_persisted_origin(&dir, None).expect("clear");
    assert_eq!(read_persisted_origin(&dir), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn persisted_origin_rejects_unvalidated_values() {
    let dir = temp_dir("origin-invalid");
    // write directly: write_persisted_origin validates on the way in after
    // the fix; plant raw files to prove the loader rejects junk.
    for junk in [
        "not a url",
        "ftp://pc.example.ts.net",
        "https://pc.example.ts.net/path",
        "https://pc.example.ts.net/?x=1",
        "https://pc.example.ts.net#frag",
        "https://",
        "https://user:pass@pc.example.ts.net",
    ] {
        std::fs::write(
            dir.join("public-origin.json"),
            format!(r#"{{"origin":"{junk}"}}"#),
        )
        .expect("plant junk");
        assert_eq!(
            read_persisted_origin(&dir),
            None,
            "junk origin must be rejected: {junk}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn serve_json_matches_only_named_device_host() {
    let json = r#"{"Web":{
      "other.tailnet.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:3000"}}},
      "pc.tailnet.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:3100"}}}
    }}"#;
    assert_eq!(
        parse_serve_status_for(json, Some("pc.tailnet.ts.net")),
        Some(3100)
    );
    assert_eq!(
        parse_serve_status_for(json, Some("missing.tailnet.ts.net")),
        None
    );
}
