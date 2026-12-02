use super::frontend;

const IMAGES: frontend::WorkerImages = frontend::WorkerImages::new(
    include_bytes!(env!(
        "AXLAUNCHER_DOWNLOAD_IMAGE",
        "Build the desktop launcher with pnpm build or pnpm dev."
    )),
    include_bytes!(env!(
        "AXLAUNCHER_ACCOUNT_IMAGE",
        "Build the desktop launcher with pnpm build or pnpm dev."
    )),
    include_bytes!(env!(
        "AXLAUNCHER_JAVA_DISCOVERY_IMAGE",
        "Build the desktop launcher with pnpm build or pnpm dev."
    )),
    include_bytes!(env!(
        "AXLAUNCHER_INSTANCE_SETTINGS_IMAGE",
        "Build the desktop launcher with pnpm build or pnpm dev."
    )),
    include_bytes!(env!(
        "AXLAUNCHER_INSTALL_IMAGE",
        "Build the desktop launcher with pnpm build or pnpm dev."
    )),
    include_bytes!(env!(
        "AXLAUNCHER_MODRINTH_IMAGE",
        "Build the desktop launcher with pnpm build or pnpm dev."
    )),
);

pub(super) fn run() -> std::process::ExitCode {
    if let Some(status) = IMAGES.dispatch() {
        return status;
    }
    #[cfg(feature = "logging-smoke")]
    if std::env::var_os("AXLAUNCHER_LOG_SMOKE").is_some() {
        return frontend::run_logging_smoke();
    }
    match frontend::run(IMAGES) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Could not start the launcher: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}
