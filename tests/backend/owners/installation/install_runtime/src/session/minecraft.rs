// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn empty_loader_objects_keep_the_vanilla_client_and_logging_downloads() {
    let vanilla = serde_json::from_str::<Version>(r#"{
        "id": "1.20.1",
        "downloads": {"client": {"url": "https://example.com/client.jar"}},
        "logging": {"client": {"argument": "${path}", "file": {"id": "client-1.12.xml", "url": "https://example.com/client.xml"}}}
    }"#).unwrap();
    let loader =
        serde_json::from_str::<Version>(r#"{"id":"forge","logging":{},"downloads":{}}"#).unwrap();
    let resolved = merge_native_inputs(vanilla.clone(), loader);
    assert_eq!(resolved.logging, vanilla.logging);
    assert_eq!(resolved.downloads, vanilla.downloads);
}
