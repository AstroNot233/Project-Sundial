// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::path::Path;
use std::process::Command;

use serde_json::Value;

use super::*;

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn packaged_main_writes_module_split_flat_files_and_flushes() {
    let fixture = Fixture::new();
    let output = Command::new(&fixture.executable)
        .current_dir(fixture.root.path())
        .env("AXLAUNCHER_LOG_SMOKE", "1")
        .env("AXLAUNCHER_DATA_DIR", fixture.data.path(DataPath::Root))
        .env("AXLAUNCHER_LOG", "info")
        .env("AXLAUNCHER_LOG_FILE", "on")
        .env("AXLAUNCHER_LOG_FILE_LEVEL", "info")
        .env("AXLAUNCHER_LOG_FORMAT", "json")
        .env_remove("CI")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "main logging smoke failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let logs = fixture.data.path(DataPath::Logs);
    let files = relative_files(logs);
    assert!(
        files.iter().all(|file| is_flat_main_file(file)),
        "{files:?}"
    );
    assert!(
        files.iter().any(|file| file.starts_with("app/")),
        "{files:?}"
    );
    assert!(
        files.iter().any(|file| file.starts_with("ui/")),
        "{files:?}"
    );

    let records = json_records(logs);
    assert!(records.iter().any(|record| {
        record["process"] == "main"
            && record["pid"].as_u64().is_some_and(|pid| pid > 0)
            && record["message"] == "main file logging smoke started"
    }));
    assert!(records.iter().any(|record| {
        record["process"] == "main" && record["message"] == "desktop module split is active"
    }));
    assert!(records.iter().any(|record| {
        record["process"] == "main" && record["message"] == "main file logging smoke stopped"
    }));
}

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn packaged_logging_smoke_requires_an_active_file_sink() {
    let fixture = Fixture::new();
    let output = Command::new(&fixture.executable)
        .current_dir(fixture.root.path())
        .env("AXLAUNCHER_LOG_SMOKE", "1")
        .env("AXLAUNCHER_DATA_DIR", fixture.data.path(DataPath::Root))
        .env("AXLAUNCHER_LOG_FILE", "off")
        .output()
        .unwrap();
    assert!(!output.status.success(), "smoke passed without a file sink");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("started no file sink"),
        "unexpected stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "run node scripts/desktop.ts smoke to supply the packaged desktop executable"]
fn packaged_worker_writes_an_isolated_worker_log_and_flushes() {
    let fixture = Fixture::new();
    let worker = fixture.accounts();
    let hold = worker.hold();
    let snapshot = account_snapshot(&fixture, &worker);
    assert!(snapshot.selected().is_none());
    drop(hold);
    worker.close_and_wait();
    fixture.wait_for_cleanup();

    let logs = fixture.data.path(DataPath::Logs);
    let files = relative_files(logs);
    assert_eq!(files.len(), 1, "{files:?}");
    let file = &files[0];
    assert!(file.starts_with("accounts/worker-accounts-"), "{file}");
    let text = std::fs::read_to_string(logs.join(file)).unwrap();
    assert!(text.contains("embedded worker started"));
    assert!(text.contains("worker request started"));
    assert!(text.contains("embedded worker stopped"));
    assert!(!files.iter().any(|file| file.contains("/main-")));
}

fn is_flat_main_file(file: &str) -> bool {
    let Some((module, name)) = file.split_once('/') else {
        return false;
    };
    !module.is_empty()
        && !module.contains('/')
        && name.starts_with("main-")
        && name.ends_with(".log")
}

fn json_records(root: &Path) -> Vec<Value> {
    relative_files(root)
        .into_iter()
        .flat_map(|file| {
            let text = std::fs::read_to_string(root.join(file)).unwrap();
            text.lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect::<Vec<_>>()
        })
        .collect()
}

fn relative_files(root: &Path) -> Vec<String> {
    let mut files = Vec::new();
    collect_files(root, root, &mut files);
    files.sort();
    files
}

fn collect_files(root: &Path, directory: &Path, files: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, files);
        } else if let Ok(relative) = path.strip_prefix(root) {
            files.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}
