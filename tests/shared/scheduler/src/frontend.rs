// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::cell::RefCell;
use std::rc::Rc;

use crate::FrontendScheduler;
use futures::executor::LocalPool;

#[test]
fn a_render_runs_after_its_reply_on_the_local_executor() {
    let mut pool = LocalPool::new();
    let scheduler = FrontendScheduler::new(pool.spawner());
    let rendered = Rc::new(RefCell::new(Vec::new()));
    let output = Rc::clone(&rendered);
    scheduler.submit("settings", async { 4_u8 }, move |value| {
        output.borrow_mut().push(value)
    });
    pool.run_until_stalled();
    assert_eq!(*rendered.borrow(), [4]);
}

#[test]
fn a_newer_key_supersedes_the_older_render() {
    let mut pool = LocalPool::new();
    let scheduler = FrontendScheduler::new(pool.spawner());
    let rendered = Rc::new(RefCell::new(Vec::new()));
    let first = Rc::clone(&rendered);
    let second = Rc::clone(&rendered);
    scheduler.submit("same", async { 1_u8 }, move |value| {
        first.borrow_mut().push(value);
    });
    scheduler.submit("same", async { 2_u8 }, move |value| {
        second.borrow_mut().push(value);
    });
    pool.run_until_stalled();
    assert_eq!(*rendered.borrow(), [2]);
}

#[test]
fn cancel_pending_discards_pending_renders() {
    let mut pool = LocalPool::new();
    let scheduler = FrontendScheduler::new(pool.spawner());
    let rendered = Rc::new(RefCell::new(0_u8));
    let output = Rc::clone(&rendered);
    scheduler.submit("cancel", async { 3_u8 }, move |value| {
        *output.borrow_mut() = value;
    });
    scheduler.cancel_pending();
    pool.run();
    assert_eq!(*rendered.borrow(), 0);
}

#[test]
fn different_keys_render_independently() {
    let mut pool = LocalPool::new();
    let scheduler = FrontendScheduler::new(pool.spawner());
    let rendered = Rc::new(RefCell::new(Vec::new()));
    let first = Rc::clone(&rendered);
    let second = Rc::clone(&rendered);
    scheduler.submit("first", async { 1_u8 }, move |value| {
        first.borrow_mut().push(value);
    });
    scheduler.submit("second", async { 2_u8 }, move |value| {
        second.borrow_mut().push(value);
    });
    pool.run_until_stalled();
    let mut values = rendered.borrow().clone();
    values.sort_unstable();
    assert_eq!(values, [1, 2]);
}

#[test]
fn dropping_the_scheduler_discards_pending_renders() {
    let mut pool = LocalPool::new();
    let scheduler = FrontendScheduler::new(pool.spawner());
    let rendered = Rc::new(RefCell::new(0_u8));
    let output = Rc::clone(&rendered);
    let (sender, receiver) = futures::channel::oneshot::channel::<u8>();
    scheduler.submit(
        "drop",
        async move { receiver.await.unwrap_or_default() },
        move |value| {
            *output.borrow_mut() = value;
        },
    );
    drop(scheduler);
    let _ = sender.send(9);
    pool.run();
    assert_eq!(*rendered.borrow(), 0);
}

#[test]
fn reliable_submissions_render_every_result_for_the_same_key() {
    let mut pool = LocalPool::new();
    let scheduler = FrontendScheduler::new(pool.spawner());
    let rendered = Rc::new(RefCell::new(Vec::new()));
    let first = Rc::clone(&rendered);
    let second = Rc::clone(&rendered);
    scheduler.submit_reliable("settings", async { 1_u8 }, move |value| {
        first.borrow_mut().push(value);
    });
    scheduler.submit_reliable("settings", async { 2_u8 }, move |value| {
        second.borrow_mut().push(value);
    });
    pool.run_until_stalled();
    assert_eq!(*rendered.borrow(), [1, 2]);
}

#[test]
fn latest_root_queries_discard_stale_errors_without_cancelling_terminals() {
    let mut pool = LocalPool::new();
    let scheduler = FrontendScheduler::new(pool.spawner());
    let rendered = Rc::new(RefCell::new(Vec::new()));
    let (old_root, delayed) = futures::channel::oneshot::channel();
    let terminal = Rc::clone(&rendered);
    scheduler.submit_reliable("settings", async { Ok("committed") }, move |result| {
        terminal.borrow_mut().push(result);
    });
    let stale = Rc::clone(&rendered);
    scheduler.submit(
        "load-data-root",
        async move { delayed.await.unwrap() },
        move |result| stale.borrow_mut().push(result),
    );
    let active = Rc::clone(&rendered);
    scheduler.submit("load-data-root", async { Ok("active") }, move |result| {
        active.borrow_mut().push(result);
    });
    pool.run_until_stalled();
    old_root.send(Err("superseded root failed")).unwrap();
    pool.run();
    assert_eq!(*rendered.borrow(), [Ok("committed"), Ok("active")]);
}

#[test]
fn cancel_pending_discards_reliable_render_callbacks() {
    let mut pool = LocalPool::new();
    let scheduler = FrontendScheduler::new(pool.spawner());
    let rendered = Rc::new(RefCell::new(0_u8));
    let output = Rc::clone(&rendered);
    scheduler.submit_reliable("settings", async { 3_u8 }, move |value| {
        *output.borrow_mut() = value;
    });
    scheduler.cancel_pending();
    pool.run();
    assert_eq!(*rendered.borrow(), 0);
}
