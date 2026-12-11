// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::Document;

use super::*;

#[test]
fn startup_without_system_access_never_scans_or_writes_the_catalog() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    assert!(matches!(
        startup(&data),
        Err(JavaCatalogError::Discovery(error)) if error.contains("not enabled")
    ));
    assert!(!data.document(Document::JavaCatalog).exists());
}
