// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Stable metric names shared by the launcher and its workers.

pub const EVENT_ADMITTED: &str = "event.bus.admitted";
pub const EVENT_REJECTED: &str = "event.bus.rejected";
pub const EVENT_INTERRUPTED: &str = "event.bus.interrupted";
pub const EVENT_DISPATCHED: &str = "event.bus.dispatched";
pub const EVENT_DISPATCH_FAILED: &str = "event.bus.dispatch_failed";
pub const EVENT_QUEUED: &str = "event.bus.queued";
pub const EVENT_ACTIVE_SCOPES: &str = "event.bus.active_scopes";
pub const EVENT_DISPATCH_DURATION: &str = "event.bus.dispatch_duration";
pub const EVENT_CALLBACK_DURATION: &str = "event.callback.duration";
pub const EVENT_CALLBACK_FAILURE: &str = "event.callback.failure";
pub const EVENT_CALLBACK_RETRY: &str = "event.callback.retry";
pub const EVENT_REJECTED_CLOSED: &str = "event.rejected.closed";
pub const EVENT_REJECTED_SCOPE_FULL: &str = "event.rejected.scope_full";
pub const EVENT_REJECTED_ACTIVE_SCOPES_FULL: &str = "event.rejected.active_scopes_full";
pub const EVENT_REJECTED_DUPLICATE: &str = "event.rejected.duplicate";
pub const EVENT_REJECTED_RESERVATION: &str = "event.rejected.reservation";

pub const WORKER_SPAWN: &str = "worker.spawn";
pub const WORKER_READY: &str = "worker.ready";
pub const WORKER_BUSY: &str = "worker.busy";
pub const WORKER_IDLE: &str = "worker.idle";
pub const WORKER_DRAIN: &str = "worker.drain";
pub const WORKER_REAP: &str = "worker.reap";
pub const WORKER_REAP_CLEAN: &str = "worker.reap.clean";
pub const WORKER_REAP_DIRTY: &str = "worker.reap.dirty";
pub const WORKER_CRASH: &str = "worker.crash";
pub const WORKER_REQUEST_DURATION: &str = "worker.request.duration";

pub const INSTALL_STARTED: &str = "install.started";
pub const INSTALL_READY: &str = "install.ready";
pub const INSTALL_FAILED: &str = "install.failed";
pub const INSTALL_CANCELLED: &str = "install.cancelled";
pub const INSTALL_DURATION: &str = "install.duration";

pub const LAUNCH_STARTED: &str = "launch.started";
pub const LAUNCH_EXITED: &str = "launch.exited";
pub const LAUNCH_FAILED: &str = "launch.failed";
pub const LAUNCH_CANCELLED: &str = "launch.cancelled";
pub const LAUNCH_DURATION: &str = "launch.duration";

pub const ACCOUNT_REQUESTS: &str = "account.requests";
pub const ACCOUNT_COMMITS: &str = "account.commits";
pub const ACCOUNT_FAILURES: &str = "account.failures";

pub const INSTANCE_COMMITS: &str = "instance.commits";
pub const INSTANCE_FAILURES: &str = "instance.failures";

pub const STORAGE_COMMITS: &str = "storage.commits";
pub const STORAGE_FAILURES: &str = "storage.failures";
pub const STORAGE_DURATION: &str = "storage.duration";

pub const NETWORK_REQUESTS: &str = "network.requests";
pub const NETWORK_FAILURES: &str = "network.failures";
pub const NETWORK_RETRIES: &str = "network.retries";
pub const NETWORK_DURATION: &str = "network.duration";

pub const DOWNLOAD_FILES: &str = "download.files";
pub const DOWNLOAD_FAILURES: &str = "download.failures";
pub const DOWNLOAD_BYTES: &str = "download.bytes";
pub const DOWNLOAD_BYTES_RECEIVED: &str = "download.bytes_received";
pub const DOWNLOAD_ACTIVE_CONNECTIONS: &str = "download.active_connections";
pub const DOWNLOAD_CONNECTION_LIMIT: &str = "download.connection_limit";
pub const DOWNLOAD_RETRIES: &str = "download.retries";
pub const DOWNLOAD_DURATION: &str = "download.duration";

pub const JAVA_DISCOVERY_RUNS: &str = "java.discovery.runs";
pub const JAVA_DISCOVERY_FAILURES: &str = "java.discovery.failures";
pub const JAVA_DISCOVERY_CANDIDATES: &str = "java.discovery.candidates";
pub const JAVA_DISCOVERY_DURATION: &str = "java.discovery.duration";
pub const JAVA_PROVISIONED: &str = "java.provisioned";

pub const UI_EVENTS_DELIVERED: &str = "ui.events.delivered";
pub const UI_EVENTS_COALESCED: &str = "ui.events.coalesced";
pub const UI_EVENTS_DROPPED: &str = "ui.events.dropped";

pub const HOOK_FAILURES: &str = "observability.hook.failures";
pub const HOOK_SINK_FAILURES: &str = "observability.hook.sink_failures";
pub const DIAGNOSTICS_DROPPED: &str = "observability.diagnostics.dropped";

pub const DESKTOP_LIFECYCLE: &str = "desktop.lifecycle.stage";
pub const DESKTOP_SHUTDOWN: &str = "desktop.shutdown";
