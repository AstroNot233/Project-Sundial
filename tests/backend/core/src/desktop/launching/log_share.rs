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

#[test]
fn upload_preview_fits_the_encoded_request_limit() {
    let files = [Candidate {
        name: "logs/console.log".to_owned(),
        content: "\n\"\\".repeat(500),
        priority: 0,
    }];
    let mut upload = Upload {
        files: Vec::new(),
        metadata: Vec::new(),
        source: "axolotl/test".to_owned(),
    };
    let limits = axlauncher_log_share::Limits {
        max_files: 5,
        max_total_bytes: 1600,
        max_request_body_bytes: 1700,
    };
    fit_upload(&mut upload, &files, &limits).unwrap();
    assert_eq!(upload.files.len(), 1);
    assert!(upload.files[0].content.contains("lines omitted"));
    assert!(serde_json::to_vec(&upload).unwrap().len() <= limits.max_request_body_bytes);
}
