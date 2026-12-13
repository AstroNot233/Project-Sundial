use super::*;

#[test]
fn restarting_a_scan_rejects_the_old_generation_and_clears_failure() {
    let mut scan = OreScan::default();
    assert!(!scan.receive(Err(InvalidSlice::Engine("failed".into())), [0, 0]));
    assert!(scan.failed());
    let obsolete = scan.generation;
    let kinds = BTreeSet::from([OreKind::Diamond]);
    assert!(
        !scan
            .missing(super::super::Camera::default(), &kinds)
            .is_empty()
    );
    assert!(!scan.is_current(obsolete));
    assert!(!scan.failed());
    assert!(scan.progress().is_some());
}
