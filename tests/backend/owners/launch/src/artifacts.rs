// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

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

    let expected = Some(fresh.canonicalize().unwrap());
    assert_eq!(crash_report(root, None, started), expected);
    assert_eq!(crash_report(root, Some(&fresh), started), expected);
    assert_eq!(crash_report(root, Some(&outside), started), None);
    assert_eq!(crash_report(root, Some(&stale), started), None);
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
