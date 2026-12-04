use std::cell::Cell;

use super::*;

fn cancel_recorder() -> (Rc<Cell<usize>>, MemoryCancel) {
    let calls = Rc::new(Cell::new(0));
    let captured = Rc::clone(&calls);
    (calls, Rc::new(move || captured.set(captured.get() + 1)))
}

#[test]
fn reloading_the_scope_cancels_an_uncommitted_edit() {
    let mut edits = MemoryEdits::default();
    let original = edits.scope();
    let (calls, cancel) = cancel_recorder();
    edits.begin(&cancel);
    edits.invalidate();
    assert_eq!(calls.get(), 1);
    assert!(!edits.scope().matches(&original));
}

#[test]
fn dropping_the_view_cancels_only_the_active_request() {
    let mut edits = MemoryEdits::default();
    let (previous_calls, previous) = cancel_recorder();
    edits.begin(&previous);
    let (current_calls, current) = cancel_recorder();
    edits.begin(&current);
    assert_eq!(previous_calls.get(), 1);
    assert_eq!(current_calls.get(), 0);
    drop(edits);
    assert_eq!(previous_calls.get(), 1);
    assert_eq!(current_calls.get(), 1);
}

#[test]
fn a_completion_must_belong_to_the_current_scope_and_request() {
    let mut edits = MemoryEdits::default();
    let scope = edits.scope();
    let (_, request) = cancel_recorder();
    let active = edits.begin(&request);
    assert!(edits.accepts(&scope, &active));
    assert!(!edits.accepts(&MemoryScope::default(), &active));
    let (_, other) = cancel_recorder();
    assert!(!edits.accepts(&scope, &Rc::downgrade(&other)));
    edits.invalidate();
    assert!(!edits.accepts(&scope, &active));
}
