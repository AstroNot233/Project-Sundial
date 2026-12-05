// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::super::tests::{FakeNetwork, PLAIN_BODY, block_on, lzma, sha1};
use super::*;

#[test]
fn bad_packed_objects_are_removed_and_stop_pending_runtime_downloads() {
    let root = tempfile::tempdir().unwrap();
    let packed = lzma(b"wrong content");
    let files = serde_json::from_value(serde_json::json!({
        "first": {"type": "file", "downloads": {
            "raw": {"url": "https://example.test/later", "sha1": sha1(PLAIN_BODY)},
            "lzma": {"url": "https://example.test/bad", "sha1": sha1(&packed)}
        }},
        "later": {"type": "file", "downloads": {
            "raw": {"url": "https://example.test/later", "sha1": sha1(PLAIN_BODY)}
        }}
    }))
    .unwrap();
    let network = FakeNetwork {
        responses: BTreeMap::from([
            ("https://example.test/bad".into(), packed),
            ("https://example.test/later".into(), PLAIN_BODY.to_vec()),
        ]),
    };

    let result = block_on(place_files(&network, root.path(), files, 1, &mut |_| {}));
    assert!(matches!(result, Err(RuntimeError::Verify { .. })));
    assert!(!root.path().join("first").exists());
    assert!(!root.path().join("later").exists());
    assert!(
        !axlauncher_storage::ManagedFile::RuntimePackedObject("first")
            .path(root.path())
            .exists()
    );
}
