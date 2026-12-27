//! Tork minidump container: round-trip, corruption, queue write.
//! Destination in repo: modules/tork_crash/tests/minidump.rs

use tork_crash::report::*;

fn sample_report() -> CrashReport {
    let mut build = BuildInfo::new("zoo-sim", "0.2.0");
    build.engine_version = "0.1.0-dev".into();
    let mut report = CrashReport::new(
        build,
        PanicInfo {
            message: "boom".into(),
            file: Some("src/main.rs".into()),
            line: Some(9),
            column: Some(3),
            thread_name: Some("main".into()),
        },
    );
    report.report_id = "1700000000001-99-0".into();
    report.breadcrumbs = vec![Breadcrumb::at(1000, "scene", "loaded savanna")];
    report.modules = vec![ModuleInfo {
        name: "libzoo.so".into(),
        version: "0.2.0".into(),
        path: "/opt/zoo/libzoo.so".into(),
    }];
    report
}

#[test]
fn minidump_round_trip_and_queue_write() {
    let dir = std::env::temp_dir().join(format!("tork_minidump_it_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let queue = ReportQueue::open(&dir).unwrap();

    let dump = Minidump::from_report(&sample_report(), Some(capture_backtrace_text()));
    let path = dump.write_to_queue(&queue).unwrap();
    assert!(path.to_string_lossy().ends_with(".dmp"));

    let bytes = std::fs::read(&path).unwrap();
    let parsed = Minidump::parse(&bytes).unwrap();
    assert_eq!(parsed, dump);
    assert_eq!(parsed.app_name, "zoo-sim");
    assert_eq!(parsed.engine_version, "0.1.0-dev");
    assert_eq!(parsed.breadcrumbs.len(), 1);
    assert_eq!(parsed.modules[0].name, "libzoo.so");

    // Corruption is detected, not silently parsed.
    let mut corrupt = bytes.clone();
    let mid = corrupt.len() / 2;
    corrupt[mid] ^= 0xff;
    assert_eq!(Minidump::parse(&corrupt), Err(MinidumpError::BadCrc));
    let _ = std::fs::remove_dir_all(&dir);
}
