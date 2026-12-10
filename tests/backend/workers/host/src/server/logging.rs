#[test]
fn every_worker_library_declares_an_allowlisted_log_module() {
    let library = axlauncher_storage::WorkerLibrary::Accounts;
    assert!(
        axlauncher_observability::known_log_module(library.log_module()).is_some(),
        "{}",
        library.name()
    );
}
