// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn deduplication_preserves_an_owned_deletion_token() {
    let record = |deduplicated, token| UploadRecord {
        uploaded: serde_json::from_value(serde_json::json!({
            "id": "example",
            "url": "https://logshare.cn/example",
            "deduplicated": deduplicated,
            "token": token,
        }))
        .unwrap(),
    };
    let original = record(false, Some("original-token"));
    let duplicate = record(true, None);
    let mut history = Vec::new();
    remember_upload(&mut history, &original);
    remember_upload(&mut history, &duplicate);
    assert!(!duplicate.is_deletable());
    assert_eq!(history.len(), 1);
    assert!(history[0].is_deletable());
}
