use std::time::Instant;

use axlauncher_event::EventMetadata;
use axlauncher_observability::{Metrics, TraceContext, metric, operation_span};

use super::{
    DataDir, DownloadOptions, InstallCancellation, InstallTarget, Progress, StagedMinecraftPack,
    java, on_worker, worker,
};

pub(in crate::desktop) fn prepare_shared(
    data: &DataDir,
    target: InstallTarget,
    options: DownloadOptions,
    cause: &EventMetadata,
    cancellation: InstallCancellation,
    stage: Option<&StagedMinecraftPack>,
    report: impl FnMut(Progress),
) -> Result<String, String> {
    let trace = TraceContext::from_parts(
        cause.trace.trace_id,
        cause.trace.span_id,
        cause.trace.parent_span_id,
    );
    let _span = operation_span("install", trace).entered();
    let started = Instant::now();
    let metrics = Metrics::global();
    metrics.counter(metric::INSTALL_STARTED).inc();
    let command = worker::Command::new(
        data,
        target.0,
        options.mirrors(),
        options.concurrency(),
        java::install_snapshot(data),
    );
    let command = match stage {
        Some(stage) => stage.configure(data, command),
        None => Ok(command),
    };
    let result = command.and_then(|command| {
        run_preparation(data, command, options, trace, cancellation.clone(), report)
    });
    let completed = if result.is_ok() {
        metric::INSTALL_READY
    } else if cancellation.is_pending() {
        metric::INSTALL_FAILED
    } else {
        metric::INSTALL_CANCELLED
    };
    metrics.counter(completed).inc();
    metrics
        .histogram(metric::INSTALL_DURATION)
        .observe(started.elapsed());
    result
}

fn run_preparation(
    data: &DataDir,
    command: worker::Command,
    options: DownloadOptions,
    trace: TraceContext,
    cancellation: InstallCancellation,
    mut report: impl FnMut(Progress),
) -> Result<String, String> {
    if !cancellation.is_pending() {
        return Err("Installation cancelled.".into());
    }
    let update = |update| {
        if let worker::Update::Progress(progress) = update {
            report(progress);
        }
    };
    on_worker(worker::install_traced(
        Some(trace),
        data,
        command,
        options.downloader(data),
        cancellation,
        |path, major| java::register_provisioned(data, &path, major),
        update,
    ))
    .map_err(|error| error.to_string())?
}
