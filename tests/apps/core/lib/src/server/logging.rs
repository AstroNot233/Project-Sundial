#[test]
fn every_worker_library_declares_an_allowlisted_log_module() {
    for library in [
        axlauncher_storage::WorkerLibrary::Downloads,
        axlauncher_storage::WorkerLibrary::Accounts,
        axlauncher_storage::WorkerLibrary::JavaDiscovery,
        axlauncher_storage::WorkerLibrary::InstanceSettings,
        axlauncher_storage::WorkerLibrary::Install,
        axlauncher_storage::WorkerLibrary::Modrinth,
    ] {
        assert!(
            axlauncher_observability::known_log_module(library.log_module()).is_some(),
            "{}",
            library.name()
        );
    }
}
