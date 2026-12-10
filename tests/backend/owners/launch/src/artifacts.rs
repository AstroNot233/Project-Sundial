// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use std::fs;

#[test]
fn crash_report_markers_must_name_a_current_file_inside_crash_reports() {
    let instance = crate::TestTempDir::new();
    let root = instance.path();
    let reports = ManagedFile::InstanceCrashReports.path(root);
    fs::create_dir(&reports).unwrap();
    let started = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(3_000);
    let stale = reports.join("stale.txt");
    fs::File::create(&stale)
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000))
        .unwrap();
    let fresh = reports.join("fresh.txt");
    let outside = root.join("outside.txt");
    fs::write(&fresh, "current crash").unwrap();
    fs::write(&outside, "outside the crash reports directory").unwrap();

    let reader = ArtifactReader::open(root).unwrap();
    let read = |marker| {
        reader
            .crash_report(marker, started)
            .and_then(|file| read_log(file, false))
    };
    assert_eq!(read(None).as_deref(), Some("current crash"));
    assert_eq!(read(Some(&fresh)).as_deref(), Some("current crash"));
    assert!(read(Some(&outside)).is_none());
    assert!(read(Some(&stale)).is_none());
}

#[test]
fn diagnostic_reads_keep_the_open_file_and_skip_hard_links() {
    let instance = crate::TestTempDir::new();
    let root = instance.path();
    let reports = ManagedFile::InstanceCrashReports.path(root);
    fs::create_dir(&reports).unwrap();
    let started = SystemTime::UNIX_EPOCH;
    let report = reports.join("current.txt");
    fs::write(&report, "original report").unwrap();
    let reader = ArtifactReader::open(root).unwrap();
    let file = reader.crash_report(Some(&report), started).unwrap();
    let unrelated = root.join("unrelated.txt");
    fs::write(&unrelated, "unrelated").unwrap();
    fs::rename(&report, reports.join("moved.txt")).unwrap();
    fs::hard_link(&unrelated, &report).unwrap();
    assert!(reader.crash_report(Some(&report), started).is_none());
    assert_eq!(read_log(file, false).as_deref(), Some("original report"));
}

#[test]
fn diagnostic_zip_contains_exactly_the_selected_entries() {
    let scratch = crate::TestTempDir::new();
    let export = scratch.path().join("report.zip");
    let entries = [BundleEntry {
        name: "logs/latest.log".into(),
        content: "redacted log".into(),
    }];
    write_bundle(&export, &entries).unwrap();
    let mut archive = zip::ZipArchive::new(fs::File::open(&export).unwrap()).unwrap();
    assert_eq!(archive.len(), 1);
    let mut content = String::new();
    archive
        .by_name("logs/latest.log")
        .unwrap()
        .read_to_string(&mut content)
        .unwrap();
    assert_eq!(content, "redacted log");
}
