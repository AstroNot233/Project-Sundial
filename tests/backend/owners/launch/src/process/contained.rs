// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::*;

/// A shell that starts a long-running grandchild and then waits itself.
fn tree_command() -> Command {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("cmd");
        command.args([
            "/C",
            "start /B ping -n 60 127.0.0.1 >NUL & ping -n 60 127.0.0.1 >NUL",
        ]);
        command
    } else {
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 60 & sleep 60"]);
        command
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[test]
fn stopping_a_tree_ends_the_child_and_its_descendants() {
    let mut child = ContainedChild::spawn(tree_command()).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(child.try_wait().unwrap().is_none());
    assert!(!child.tree.is_empty().unwrap());
    let started = Instant::now();
    child.stop_tree().unwrap();
    assert!(started.elapsed() < DRAIN_LIMIT);
    assert!(child.try_wait().unwrap().is_some());
    assert!(child.tree.is_empty().unwrap());
}

#[test]
fn a_finished_child_still_has_its_leftover_descendants_stopped() {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("cmd");
        command.args(["/C", "start /B ping -n 60 127.0.0.1 >NUL"]);
        command
    } else {
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 60 &"]);
        command
    };
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = ContainedChild::spawn(command).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "the shell did not exit");
        std::thread::sleep(Duration::from_millis(20));
    }
    #[cfg(windows)]
    assert!(!child.tree.is_empty().unwrap());
    #[cfg(unix)]
    assert!(
        child.signalled,
        "the group was signalled before reaping its leader"
    );
    child.stop_tree().unwrap();
    assert!(child.tree.is_empty().unwrap());
}
