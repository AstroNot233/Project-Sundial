//! Runs the launcher's embedded libraries in on-demand worker processes.

pub mod accounts;
#[path = "downloads/client.rs"]
mod download_client;
#[path = "downloads/progress.rs"]
mod download_progress;
pub mod downloads;
#[path = "workers/installation.rs"]
pub mod installation;
pub mod instance_settings;
#[path = "workers/java_discovery.rs"]
pub mod java_discovery;
#[path = "workers/modrinth.rs"]
pub mod modrinth;

mod account_client;
mod bootstrap;
mod client;
#[path = "workers/dns.rs"]
mod dns;
mod installer_client;
mod native;
mod path;
mod process;
mod protocol;
mod server;
#[path = "workers/settings_client.rs"]
mod settings_client;

pub use account_client::{DesktopAccounts, ObserveCommit};
pub use bootstrap::{Images, WorkerShutdown};
pub use client::{
    Cancellation, Lease, LifecycleObserver, LifecycleSubscription, Request, Service, WorkerKind,
    WorkerLifecycle, WorkerState, subscribe_lifecycle,
};
pub use dns::{configure_dns, dns_resolution};
pub use native::Image;
pub use protocol::Event;
pub use server::{Callbacks, Responder, Retention, serve, serve_with_callbacks};
