use serde_json::{json, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};
use wulu_memory::{read, sidecars};

#[test]
fn typescript_differential() {
    let output = Command::new("node")
        .arg("tests/oracle.mjs")
        .output()
        .expect("requires Node 24");
    assert!(
        output.status.success(),
        "synthetic TypeScript baseline failed"
    );
    let data: Value = serde_json::from_slice(&output.stdout).unwrap();
    let cases = data["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 7);
    for case in cases {
        let name = &case["name"];
        let report = read(case["input"].as_str().unwrap().as_bytes()).unwrap();
        assert_eq!(report.issues.len(), case["expectedIssues"], "{name}");
        assert_eq!(report.summary()["stats"], case["stats"], "{name}");
        assert!(
            json!(report.records_for_comparison()) == case["records"],
            "record mismatch in {name}"
        );
        if report.issues.is_empty() {
            let searches = json!([
                report.search("", &[], 50).unwrap(),
                report.search("  rust   SQL ", &["DB", "中文"], 3).unwrap(),
                report.search("", &["db"], 2).unwrap()
            ]);
            assert!(searches == case["searches"], "search mismatch in {name}");
        } else {
            assert!(report.search("", &[], 10).is_err())
        }
    }
    let files = serde_json::from_value(data["files"].clone()).unwrap();
    assert_eq!(json!(sidecars::diaries(&files)), data["diaries"]);
    assert_eq!(
        json!(sidecars::pending(&files, data["date"].as_str().unwrap()).unwrap()),
        data["pending"]
    );
}

#[test]
fn no_silent_upgrades_or_partial_search() {
    for bad in [
        r#""version":2"#,
        r#""future":1"#,
        r#""source":{"kind":"import","v":2}"#,
        r#""trust":"unknown""#,
        r#""trust":null"#,
        r#""source":null"#,
        r#""text":false"#,
        r#""layer":"new""#,
        r#""id":"other""#,
    ] {
        let line = format!(r#"{{"id":"x","memoryId":"a","type":"add","ts":1,{bad}}}"#);
        let r = read(line.as_bytes()).unwrap();
        assert_eq!(r.summary()["issues"][0]["code"], "unsupported_schema");
        assert!(r.search("", &[], 2).is_err());
    }
    let input =
        b"{\"id\":\"1\",\"type\":\"add\",\"memoryId\":\"m\",\"ts\":9007199254740992}\n\xff\n";
    let s = read(&input[..]).unwrap().summary();
    assert_eq!(
        s["issues"],
        json!([{"line":1,"code":"unsafe_timestamp"},{"line":2,"code":"invalid_utf8"}])
    );
}

#[test]
fn limits_stop_processing() {
    assert!(matches!(
        read(&vec![b'x'; 1024 * 1024 + 1][..]),
        Err("input_limit")
    ));
    assert!(matches!(read(&vec![b'\n'; 100001][..]), Err("input_limit")));
    let chunk = vec![b' '; 1024 * 1024 - 1];
    let mut buf = chunk;
    buf.push(b'\n');
    assert!(matches!(read(&buf.repeat(33)[..]), Err("input_limit")));
}

#[test]
fn cli_reveals_no_content_or_paths() {
    let exe = env!("CARGO_BIN_EXE_wulu-memory");
    let mut child = Command::new(exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(br#"{"id":"hidden","type":"add","memoryId":"hidden","ts":0,"text":"hidden","tags":["hidden"]}
{"hidden":"hidden"}
hidden"#).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stderr.is_empty());
    assert!(!String::from_utf8_lossy(&out.stdout).contains("hidden"));
    let denied = Command::new(exe).arg("hidden").output().unwrap();
    assert_eq!(denied.status.code(), Some(2));
    assert!(!String::from_utf8_lossy(&denied.stderr).contains("hidden"));
}

#[test]
fn malformed_message_and_archive() {
    let files = [
        (
            "future/delivered/2025-01-01.md".to_string(),
            "#### Message archived".to_string(),
        ),
        (
            "future/2025-01-02.md".to_string(),
            "#### Message !".to_string(),
        ),
    ]
    .into();
    assert!(sidecars::pending(&files, "2025-01-01").unwrap().is_empty());
    assert_eq!(
        sidecars::pending(&files, "2025-01-02"),
        Err("missing_message_id")
    );
}
