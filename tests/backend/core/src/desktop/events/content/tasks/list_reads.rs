// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::mpsc;
use std::time::Duration;

use super::*;
use crate::desktop::content::runtime;

fn revision_list(revision: u64) -> ReadResult {
    Ok(ContentList {
        entries: Vec::new(),
        refresh: None,
        revision,
        needs_refresh: false,
    })
}

fn source(data: &DataDir) -> ListSource {
    let instance = ContentInstance::profile_entry(
        data.path(DataPath::Profiles).join("example"),
        "test".into(),
        false,
    );
    ListSource::new(&instance, data)
}

#[test]
fn simultaneous_callers_share_one_read_even_after_the_first_caller_leaves() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let source = source(&data);
    let reads = ListReads::default();
    let runtime = runtime().unwrap();
    let (entered, started) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let first = reads.start(runtime, &source, 1, move || {
        entered.send(()).unwrap();
        wait.recv_timeout(Duration::from_secs(5)).unwrap();
        revision_list(1)
    });
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(first);
    let second = reads.start(runtime, &source, 1, || panic!("read started again"));
    let third = reads.start(runtime, &source, 1, || panic!("read started again"));
    assert!(second.covers(&source, 1));
    release.send(()).unwrap();
    assert_eq!(runtime.block_on(second.result()).unwrap().revision, 1);
    assert_eq!(runtime.block_on(third.result()).unwrap().revision, 1);
}

#[test]
fn a_new_revision_waits_for_the_old_read_and_then_gets_its_own_result() {
    let root = tempfile::tempdir().unwrap();
    let data = DataDir::isolated(root.path()).unwrap();
    let source = source(&data);
    let reads = ListReads::default();
    let runtime = runtime().unwrap();
    let (release, wait) = mpsc::channel();
    let first = reads.start(runtime, &source, 1, move || {
        wait.recv_timeout(Duration::from_secs(5)).unwrap();
        revision_list(1)
    });
    let pending = reads.start(runtime, &source, 2, || panic!("reads overlapped"));
    assert!(!pending.covers(&source, 2));
    release.send(()).unwrap();
    assert_eq!(runtime.block_on(first.result()).unwrap().revision, 1);
    assert_eq!(runtime.block_on(pending.result()).unwrap().revision, 1);
    let next = reads.start(runtime, &source, 2, || revision_list(2));
    assert!(next.covers(&source, 2));
    assert_eq!(runtime.block_on(next.result()).unwrap().revision, 2);
}
