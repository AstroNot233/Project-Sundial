#[test]
fn every_worker_library_declares_an_allowlisted_log_module() {
    use axlauncher_storage::WorkerLibrary;
    for library in [WorkerLibrary::Accounts, WorkerLibrary::SeedMap] {
        assert!(
            axlauncher_observability::known_log_module(library.log_module()).is_some(),
            "{}",
            library.name()
        );
    }
}
