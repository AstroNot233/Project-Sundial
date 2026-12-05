// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::fs;

use axlauncher_storage::Document;

use super::*;
use crate::test_support::TempRoot;

#[test]
fn rollout_defaults_and_updates_round_trip() {
    let root = TempRoot::new();
    assert_eq!(load(root.path()).unwrap(), Rollout::default());

    update(root.path(), |rollout| {
        rollout.experiment.bucket = ExperimentBucket::B;
        rollout.experiment.variant = Some("new-installer".into());
        rollout.cloud_control.enabled = true;
        rollout
            .cloud_control
            .flags
            .insert("content_search".into(), Value::Bool(true));
        rollout.release.active = ReleaseSlot::Green;
        rollout.release.green_version = Some("0.2.0".into());
    })
    .unwrap();

    let loaded = load(root.path()).unwrap();
    assert_eq!(loaded.experiment.bucket, ExperimentBucket::B);
    assert_eq!(loaded.experiment.variant.as_deref(), Some("new-installer"));
    assert!(loaded.cloud_control.enabled);
    assert_eq!(
        loaded.cloud_control.flags.get("content_search"),
        Some(&Value::Bool(true))
    );
    assert_eq!(loaded.release.active, ReleaseSlot::Green);
    assert_eq!(loaded.release.green_version.as_deref(), Some("0.2.0"));
}

#[test]
fn another_rollout_schema_is_never_replaced() {
    let root = TempRoot::new();
    let path = Document::Rollout.path(root.path());
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let contents = br#"{"schema_version":9}"#;
    fs::write(&path, contents).unwrap();

    assert!(matches!(
        update(root.path(), |_| ()),
        Err(RolloutError::RefusedSchema { found: 9, .. })
    ));
    assert_eq!(fs::read(path).unwrap(), contents);
}
