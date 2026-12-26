use std::path::PathBuf;
use tork_crash::report::*;

fn sample_report() -> CrashReport {
    let mut build = BuildInfo::new("zoo-sim", "0.2.0");
    build.build_id = "abc123".into();
    build.channel = "beta".into();
    let mut report = CrashReport::new(
        build,
        PanicInfo {
            message: "index out of bounds: \"len is 3\" \\ path\nnext".into(),
            file: Some("/home/alice/game/src/main.rs".into()),
            line: Some(42),
            column: Some(7),
            thread_name: Some("main".into()),
        },
    );
    let mut ring = BreadcrumbRing::new(3);
    for i in 0..5 {
        ring.push(Breadcrumb::at(1000 + i, "ui", format!("clicked {i}")));
    }
    report.breadcrumbs = ring.snapshot();
    report.modules = vec![ModuleInfo {
        name: "libzoo.so".into(),
        version: "0.2.0".into(),
        path: "/home/alice/game/libzoo.so".into(),
    }];
    report.tags.insert("scene".into(), "savanna".into());
    report
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tork_crash_test_{}_{}", std::process::id(), tag));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn json_escapes_and_contains_all_sections() {
    let json = sample_report().to_json();
    assert!(json.contains("\"schema_version\":1"));
    assert!(json.contains("\"app_name\":\"zoo-sim\""));
    assert!(json.contains("\\\"len is 3\\\""));
    assert!(json.contains("\\\\ path\\nnext"));
    assert!(json.contains("\"line\":42"));
    assert!(json.contains("\"user_consent\":false"));
    assert!(json.contains("\"breadcrumbs\":["));
    assert!(json.contains("\"threads\":["));
    assert!(json.contains("\"modules\":["));
    assert!(json.contains("\"scene\":\"savanna\""));
    // Balanced braces/brackets outside strings is implied by the
    // writer; a cheap sanity check:
    assert!(json.starts_with('{') && json.ends_with('}'));
}

#[test]
fn breadcrumb_ring_evicts_oldest() {
    let report = sample_report();
    let msgs: Vec<&str> = report.breadcrumbs.iter().map(|c| c.message.as_str()).collect();
    assert_eq!(msgs, vec!["clicked 2", "clicked 3", "clicked 4"]);
    let mut zero = BreadcrumbRing::new(0);
    zero.record("ui", "ignored");
    assert!(zero.is_empty());
}

#[test]
fn redaction_scrubs_paths_usernames_and_emails() {
    let redactor = Redactor::new().with_username("alice").with_home_path("/home/alice");
    let redacted = sample_report().redacted(&redactor);
    let json = redacted.to_json();
    assert!(!json.contains("alice"), "username leaked: {json}");
    assert!(json.contains("~/game/src/main.rs"));
    assert_eq!(
        redactor.scrub("open /home/bob/save.dat and C:\\Users\\carol\\save.dat, mail bob@example.com"),
        "open /home/<user>/save.dat and C:\\Users\\<user>\\save.dat, mail <email>"
    );
    // Whole-word only: a username inside a longer word survives.
    assert_eq!(redactor.scrub("malice aforethought"), "malice aforethought");
}

#[test]
fn queue_atomic_enqueue_pending_ack_prune() {
    let dir = temp_dir("queue");
    let queue = ReportQueue::open(&dir).unwrap();
    let mut paths = Vec::new();
    for i in 0..4 {
        let mut r = sample_report();
        r.report_id = format!("100{i}-report");
        paths.push(queue.enqueue(&r).unwrap());
    }
    assert_eq!(queue.pending_count(), 4);
    // No temp files left behind, content is the report JSON.
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert!(names.iter().all(|n| n.ends_with(".json")), "{names:?}");
    assert!(queue.read(&paths[0]).unwrap().contains("\"report_id\":\"1000-report\""));
    // Prune to 2: oldest removed first.
    assert_eq!(queue.prune(2, 0).unwrap(), 2);
    let pending = queue.pending().unwrap();
    assert!(pending[0].to_string_lossy().contains("1002"));
    queue.ack(&pending[0]).unwrap();
    assert_eq!(queue.pending_count(), 1);
    // Byte-limit prune removes the rest.
    assert_eq!(queue.prune(10, 1).unwrap(), 1);
    assert_eq!(queue.pending_count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn queue_rejects_path_traversal_ids() {
    let dir = temp_dir("traversal");
    let queue = ReportQueue::open(&dir).unwrap();
    let mut r = sample_report();
    r.report_id = "../escape".into();
    assert!(queue.enqueue(&r).is_err());
    assert!(queue.ack(&dir.join("../outside.json")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn upload_requires_consent_and_valid_endpoint() {
    let config = UploadConfig::new("https://crashes.example.com/v1/reports");
    let redactor = Redactor::new().with_username("alice");
    // No consent -> refused, even with a valid endpoint.
    assert_eq!(
        build_payload(&sample_report(), &config, &redactor),
        Err(UploadError::ConsentDenied)
    );
    let mut report = sample_report();
    report.user_consent = true;
    let bad = UploadConfig::new("ftp://example.com/x");
    assert!(matches!(build_payload(&report, &bad, &redactor), Err(UploadError::InvalidEndpoint(_))));
    let payload = build_payload(&report, &config, &redactor).unwrap();
    assert_eq!(payload.method, "POST");
    assert!(!payload.body.contains("alice"), "unredacted body: {}", payload.body);
    assert!(payload.headers.iter().any(|(k, v)| k == "Content-Type" && v == "application/json"));
    let len_header = payload.headers.iter().find(|(k, _)| k == "Content-Length").unwrap();
    assert_eq!(len_header.1, payload.body.len().to_string());
}

#[test]
fn retry_policy_backoff_and_status_rules() {
    let policy = RetryPolicy { max_attempts: 4, base_delay_ms: 1000, max_delay_ms: 10_000 };
    assert!(policy.delay_for_attempt(0, 7).is_none());
    assert!(policy.delay_for_attempt(4, 7).is_none());
    let d1 = policy.delay_for_attempt(1, 7).unwrap();
    assert!((500..=1000).contains(&d1), "d1={d1}");
    let d3 = policy.delay_for_attempt(3, 7).unwrap();
    assert!((2000..=4000).contains(&d3), "d3={d3}");
    // Deterministic for the same seed.
    assert_eq!(policy.delay_for_attempt(2, 42), policy.delay_for_attempt(2, 42));
    assert!(policy.should_retry(None, 1));
    assert!(policy.should_retry(Some(429), 1));
    assert!(policy.should_retry(Some(503), 1));
    assert!(!policy.should_retry(Some(400), 1));
    assert!(!policy.should_retry(Some(503), 4));
    // Retry-After honoured and clamped.
    assert_eq!(policy.delay_with_retry_after(1, 7, Some(3)), Some(3000));
    assert_eq!(policy.delay_with_retry_after(1, 7, Some(999)), Some(10_000));
}

#[test]
fn hook_build_report_and_install_once() {
    let dir = temp_dir("hook");
    let mut config = CrashConfig::new(BuildInfo::new("zoo-sim", "0.2.0"), &dir);
    config.include_modules = false;
    let report = tork_crash::report::hook::build_report(
        &config,
        vec![Breadcrumb::at(1, "scene", "loaded savanna")],
        "boom".into(),
        Some("src/main.rs".into()),
        Some(9),
        Some(3),
    );
    assert_eq!(report.panic.message, "boom");
    assert_eq!(report.breadcrumbs.len(), 1);
    assert!(!report.user_consent);
    assert!(report.threads[0].crashed);

    // Installing is opt-in and idempotent; a real panic in a
    // caught thread enqueues a report file.
    assert!(install_panic_hook(config));
    assert!(is_installed());
    record_breadcrumb("ui", "pressed play");
    set_user_consent(true);
    let handle = std::thread::spawn(|| panic!("hook test panic"));
    assert!(handle.join().is_err());
    let queue = ReportQueue::open(&dir).unwrap();
    let pending = queue.pending().unwrap();
    assert_eq!(pending.len(), 1);
    let body = queue.read(&pending[0]).unwrap();
    assert!(body.contains("hook test panic"), "{body}");
    assert!(body.contains("pressed play"), "{body}");
    assert!(body.contains("\"user_consent\":true"), "{body}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn loaded_modules_is_best_effort() {
    // On Linux this lists file-backed mappings; elsewhere empty.
    // Either way it must not panic and names must be non-empty.
    for m in loaded_modules() {
        assert!(!m.name.is_empty());
        assert!(!m.path.is_empty());
    }
}
