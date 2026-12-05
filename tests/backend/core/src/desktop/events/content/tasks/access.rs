// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn operation_preparation_allows_launch_and_the_write_phase_excludes_it() {
    let tasks = ContentTasks::new();
    let path = Path::new("instance");
    let operation = tasks.admit_operation(path).unwrap();
    let running = tasks.hold_running(path).unwrap();
    assert!(matches!(
        tasks.hold_mutation(path),
        Err(OperationError::Running)
    ));
    drop(running);

    let write = tasks.hold_mutation(path).unwrap();
    assert!(matches!(
        tasks.hold_running(path),
        Err(ReserveError::TimedOut)
    ));
    assert!(!tasks.state.lock().unwrap().allows_refresh(path));
    drop(write);

    let running = tasks.hold_running(path).unwrap();
    drop(operation);
    assert!(tasks.state.lock().unwrap().allows_refresh(path));
    drop(running);
    assert!(tasks.state.lock().unwrap().directories.is_empty());
}
