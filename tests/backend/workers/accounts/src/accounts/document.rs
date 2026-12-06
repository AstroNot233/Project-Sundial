// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;

use axlauncher_storage::{DataDir, Document};
use uuid::Uuid;

use super::*;
use crate::test_support::TempRoot;

#[test]
fn an_account_identity_and_selection_land_in_their_layers() {
    let temp = TempRoot::new();
    let data = DataDir::isolated(temp.path()).unwrap();
    let file = AccountFile::new(data.clone(), "device".into());
    let launcher = file.read().unwrap().active().id();

    let id = file
        .update(|root| root.add_offline(launcher, McAccount::offline("Player", None)?))
        .unwrap();

    let account = data.layers().archive().join(id.directory_id());
    assert!(Document::Identity.path(&account).is_file());
    assert!(account.join(".axolotl/cosmetics").is_dir());
    assert!(Document::Preferences.path(&account).is_file());
    let archive: Value =
        serde_json::from_slice(&fs::read(Document::Archive.path(data.layers().archive())).unwrap())
            .unwrap();
    assert_eq!(archive["selected_account"], id.directory_id());
    let launchers: Value = serde_json::from_slice(
        &fs::read(Document::Launchers.path(data.layers().device_user())).unwrap(),
    )
    .unwrap();
    assert_eq!(launchers["launchers"].as_array().unwrap().len(), 1);
}

#[test]
fn offline_and_microsoft_accounts_with_one_uuid_keep_distinct_l3_directories() {
    let uuid = Uuid::new_v4();
    let offline = AccountId::Offline(uuid);
    let microsoft = AccountId::Microsoft(uuid);
    assert_ne!(offline.directory_id(), microsoft.directory_id());
}
