// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn exported_json_redacts_object_keys_and_credential_fields() {
    let redactor = axlauncher_crash_analysis::Redactor::new()
        .unwrap()
        .with_identity("PlayerName", "0123456789abcdef0123456789abcdef", None)
        .unwrap();
    let mut document = serde_json::json!({
        "players": {"PlayerName": {"refreshToken": "unknown-secret"}},
        "args": ["C:\\Users\\Sample\\game", "192.168.1.20", "0123456789abcdef0123456789abcdef"],
    });
    let mut counts = RedactionCounts::default();
    redact_json(&redactor, &mut document, &mut counts);
    assert_eq!(
        document["players"]["[player]"]["refreshToken"],
        "[redacted]"
    );
    assert_eq!(
        document["args"],
        serde_json::json!(["[user-path]\\game", "[ip]", "[player]"])
    );
    assert_eq!(
        (counts.tokens, counts.user_paths, counts.ips, counts.player),
        (1, 1, 1, 2)
    );
}

#[test]
fn export_and_share_use_the_same_redaction_for_comma_separated_tokens() {
    use axlauncher_spi::game::{GameTermination, StartupFailure};
    let root = tempfile::tempdir().unwrap();
    let report = RunReport {
        analysis: axlauncher_crash_analysis::Analysis::default(),
        termination: GameTermination::StartupFailed(StartupFailure::JvmInit),
        console_log: root.path().join("console.log"),
        version: "1.21".to_owned(),
        entries: vec![BundleEntry {
            name: "logs/latest.log".to_owned(),
            content: "ModLauncher running: [--accessToken, older-credential]".to_owned(),
        }],
        redactor: axlauncher_crash_analysis::Redactor::new()
            .unwrap()
            .with_secrets(vec!["current-credential".to_owned()]),
        notices: Vec::new(),
    };
    let expected = "ModLauncher running: [--accessToken, [redacted]]";
    let share = redacted_files(&report, |name| name.starts_with("logs/")).unwrap();
    assert_eq!(share[0].0.content, expected);
    let path = root.path().join("diagnostics.zip");
    export(&report, &path).unwrap();
    let mut entries = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut entries.by_name("logs/latest.log").unwrap(), &mut text)
        .unwrap();
    assert_eq!(text, expected);
}
