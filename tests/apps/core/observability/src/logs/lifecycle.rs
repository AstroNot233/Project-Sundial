// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

use super::*;

const PROBE_MODE: &str = "AXLAUNCHER_LOG_TEST_MODE";
const PROBE_ROOT: &str = "AXLAUNCHER_LOG_TEST_ROOT";
const PROBE_FILTER: &str = "file_logging_probe_child";

#[test]
fn file_environment_values_are_strict_and_case_insensitive() {
    assert_eq!(parse_file_logging_enabled(OsStr::new(" OFF ")), Some(false));
    assert_eq!(
        parse_file_logging_enabled(OsStr::new("enabled")),
        Some(true)
    );
    assert_eq!(parse_file_logging_enabled(OsStr::new("sometimes")), None);
    assert_eq!(parse_file_level("warning"), Some(LevelFilter::WARN));
    assert_eq!(parse_file_level("DEBUG"), Some(LevelFilter::DEBUG));
    assert_eq!(parse_file_level("verbose"), None);
}

#[test]
fn file_logging_disable_switch_creates_no_files() {
    let root = tempfile::tempdir().unwrap();
    let output = run_probe("disable", root.path(), &[("AXLAUNCHER_LOG_FILE", "off")]);
    assert_success(&output);
    assert!(log_files(root.path()).is_empty());
}

#[test]
fn disabled_worker_logging_keeps_stderr_to_warn_and_error() {
    let root = tempfile::tempdir().unwrap();
    let output = run_probe(
        "worker_disabled",
        root.path(),
        &[("AXLAUNCHER_LOG_FILE", "off")],
    );
    assert_success(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("worker warn probe"));
    assert!(!stderr.contains("worker info probe"));
    assert!(!stderr.contains("\u{1b}["));
    assert!(log_files(root.path()).is_empty());
}

#[test]
fn worker_handoff_fallback_uses_bounded_stderr_diagnostics() {
    let root = tempfile::tempdir().unwrap();
    let output = run_probe("worker_diagnostics", root.path(), &[]);
    assert_success(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("worker warn probe"));
    assert!(!stderr.contains("worker info probe"));
    assert!(log_files(root.path()).is_empty());
}

#[test]
fn worker_file_failure_degrades_to_bounded_stderr_diagnostics() {
    let root = tempfile::tempdir().unwrap();
    let output = run_probe("worker_file_failure", root.path(), &[]);
    assert_success(&output);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("file logging unavailable: invalid worker kind"));
    assert!(stderr.contains("worker warn probe"));
    assert!(!stderr.contains("worker info probe"));
    assert!(log_files(root.path()).is_empty());
}

#[test]
fn file_level_override_narrows_the_sink_without_changing_the_filter() {
    let root = tempfile::tempdir().unwrap();
    let output = run_probe(
        "level",
        root.path(),
        &[("AXLAUNCHER_LOG_FILE_LEVEL", "warn")],
    );
    assert_success(&output);
    let logs = read_logs(root.path());
    assert!(!logs.contains("hidden info"));
    assert!(logs.contains("visible warn"));
}

#[test]
fn json_file_records_carry_process_and_pid() {
    let root = tempfile::tempdir().unwrap();
    let output = run_probe(
        "json",
        root.path(),
        &[
            ("AXLAUNCHER_LOG_FORMAT", "json"),
            ("AXLAUNCHER_LOG_FILE_LEVEL", "info"),
        ],
    );
    assert_success(&output);
    let record: Value = serde_json::from_str(read_logs(root.path()).trim()).unwrap();
    assert_eq!(record["process"], "main");
    assert!(record["pid"].as_u64().is_some_and(|pid| pid > 0));
    assert_eq!(record["message"], "json probe");
}

#[test]
fn panic_hook_flushes_the_last_record_before_delegating() {
    let root = tempfile::tempdir().unwrap();
    let output = run_probe("panic", root.path(), &[]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("panic flush probe"));
    let logs = read_logs(root.path());
    assert!(logs.contains("before panic"));
    assert!(logs.contains("panic: panic flush probe"));
}

#[test]
fn file_logging_probe_child() {
    let Some(mode) = std::env::var_os(PROBE_MODE) else {
        return;
    };
    let root = PathBuf::from(std::env::var_os(PROBE_ROOT).expect("probe root"));
    match mode.to_str().expect("probe mode") {
        "disable" => disabled_probe(&root),
        "level" => level_probe(&root),
        "json" => json_probe(&root),
        "panic" => panic_probe(&root),
        "worker_disabled" => worker_disabled_probe(&root),
        "worker_diagnostics" => worker_diagnostics_probe(),
        "worker_file_failure" => worker_file_failure_probe(&root),
        other => panic!("unknown probe mode {other}"),
    }
}

fn disabled_probe(root: &Path) {
    init_main_from_environment(root).unwrap();
    tracing::info!(target: "axlauncher_core::logging_probe", "disabled info");
    assert!(shutdown().is_none());
}

fn level_probe(root: &Path) {
    init_main_from_environment(root).unwrap();
    tracing::info!(target: "axlauncher_core::logging_probe", "hidden info");
    tracing::warn!(target: "axlauncher_core::logging_probe", "visible warn");
    let report = shutdown().expect("file sink");
    assert!(!report.timed_out);
    assert_eq!(report.stats.written_records, 1);
}

fn json_probe(root: &Path) {
    init_main_from_environment(root).unwrap();
    tracing::info!(target: "axlauncher_core::logging_probe", "json probe");
    let report = shutdown().expect("file sink");
    assert!(!report.timed_out);
}

fn panic_probe(root: &Path) {
    init_main_from_environment(root).unwrap();
    tracing::info!(target: "axlauncher_core::logging_probe", "before panic");
    panic!("panic flush probe");
}

fn worker_disabled_probe(root: &Path) {
    init_worker_from_environment(root, "app", "downloads").unwrap();
    worker_diagnostic_records();
    assert!(shutdown().is_none());
}

fn worker_diagnostics_probe() {
    init_worker_diagnostics_from_environment().unwrap();
    worker_diagnostic_records();
    assert!(shutdown().is_none());
}

fn worker_file_failure_probe(root: &Path) {
    init_worker_from_environment(root, "app", "Bad Kind").unwrap();
    worker_diagnostic_records();
    assert!(shutdown().is_none());
}

fn worker_diagnostic_records() {
    tracing::info!(target: "axlauncher_worker::logging_probe", "worker info probe");
    tracing::warn!(target: "axlauncher_worker::logging_probe", "worker warn probe");
}

fn run_probe(mode: &str, root: &Path, environment: &[(&str, &str)]) -> Output {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([PROBE_FILTER, "--nocapture", "--test-threads=1"])
        .env(PROBE_MODE, mode)
        .env(PROBE_ROOT, root)
        .env("AXLAUNCHER_LOG", "info")
        .env("AXLAUNCHER_LOG_FORMAT", "text")
        .env("AXLAUNCHER_LOG_FILE", "on")
        .env("AXLAUNCHER_LOG_FILE_LEVEL", "info")
        .env_remove("CI");
    for (key, value) in environment {
        command.env(key, value);
    }
    command.output().unwrap()
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "probe failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn log_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_files(root, &mut files);
    files
}

fn collect_files(directory: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(&path, files);
        } else {
            files.push(path);
        }
    }
}

fn read_logs(root: &Path) -> String {
    log_files(root)
        .into_iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .collect()
}
