use std::path::PathBuf;

use axlauncher_observability::ShutdownReport;

use crate::native::{LOG_KIND_VARIABLE, LOG_ROOT_VARIABLE};

/// Owns the worker library's file sink for the lifetime of its service loop.
pub(crate) struct WorkerLogging {
    active: bool,
    kind: String,
}

impl WorkerLogging {
    pub(crate) fn start() -> Self {
        let Some(directory) = std::env::var_os(LOG_ROOT_VARIABLE).map(PathBuf::from) else {
            return unavailable_with_diagnostics(&format!("{LOG_ROOT_VARIABLE} is not set"));
        };
        let Some(kind) = std::env::var(LOG_KIND_VARIABLE).ok() else {
            return unavailable_with_diagnostics(&format!("{LOG_KIND_VARIABLE} is not set"));
        };
        let Some(module) = module_for_kind(&kind) else {
            return unavailable_with_diagnostics(&format!("unknown worker log kind {kind:?}"));
        };
        if let Err(error) =
            axlauncher_observability::init_worker_from_environment(directory, module, &kind)
        {
            return unavailable_with_diagnostics(&error.to_string());
        }
        tracing::info!(
            target: "axlauncher_worker::logging",
            worker_kind = %kind,
            "embedded worker started"
        );
        Self { active: true, kind }
    }
}

impl Drop for WorkerLogging {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        tracing::info!(
            target: "axlauncher_worker::logging",
            worker_kind = %self.kind,
            "embedded worker stopped"
        );
        if let Some(ShutdownReport {
            timed_out: true, ..
        }) = axlauncher_observability::shutdown()
        {
            eprintln!("axlauncher file logging: worker shutdown timed out");
        }
    }
}

fn unavailable_with_diagnostics(reason: &str) -> WorkerLogging {
    if let Err(error) = axlauncher_observability::init_worker_diagnostics_from_environment() {
        eprintln!("axlauncher worker diagnostics unavailable: {error}");
    }
    eprintln!("axlauncher file logging unavailable for this worker: {reason}");
    WorkerLogging {
        active: false,
        kind: String::new(),
    }
}

fn module_for_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "downloads" => Some("downloads"),
        "accounts" => Some("accounts"),
        "java-discovery" => Some("java"),
        "instance-settings" => Some("settings"),
        "install" => Some("install"),
        "modrinth" => Some("content"),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../../../../../tests/apps/core/lib/src/server/logging.rs"]
mod tests;
