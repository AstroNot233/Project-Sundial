// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn an_installation_check_and_a_mutation_cannot_overlap_in_one_directory() {
    let tasks = ContentTasks::new();
    let directory = Path::new("game");
    let check = tasks.hold_inspection(directory).unwrap();
    assert!(matches!(
        tasks.admit_operation(directory),
        Err(OperationError::Busy)
    ));
    drop(check);
    let operation = tasks.admit_operation(directory).unwrap();
    assert!(tasks.hold_inspection(directory).is_err());
    assert!(tasks.hold_inspection(Path::new("other")).is_ok());
    drop(operation);
    assert!(tasks.hold_inspection(directory).is_ok());
}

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
