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
