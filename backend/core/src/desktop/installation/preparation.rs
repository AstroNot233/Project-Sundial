use std::{fs::File, time::Instant};

use axlauncher_event::EventMetadata;
use axlauncher_observability::{Metrics, TraceContext, metric, operation_span};

use super::{
    DataDir, DownloadOptions, InstallCancellation, InstallPurpose, InstallRequest, InstallStages,
    InstallTarget, Progress, StagedMinecraftPack, TaskOwner, TaskStages, java,
    lock_active_workspace, on_worker, worker,
};

impl InstallRequest {
    pub(super) fn admit(
        &self,
        task: Option<TaskStages>,
        purpose: InstallPurpose,
    ) -> Result<(Option<File>, TaskStages, Option<TaskOwner>), String> {
        let workspace = lock_active_workspace(&self.data)?;
        let (stages, owner) = match task {
            Some(stages) => (stages, None),
            None => {
                let owner = self.begin_task(purpose)?;
                (owner.stages(), Some(owner))
            }
        };
        Ok((workspace, stages, owner))
    }
}

impl InstallTarget {
    /// Shared installations exclude isolated runtimes and unsupported loaders.
    pub fn for_game(game: &super::Game) -> Option<Self> {
        if game.is_runtime_isolated() {
            return None;
        }
        let game_version = game.minecraft.clone();
        if game.is_vanilla() {
            return Some(Self(worker::Target::new(game_version, None), None));
        }
        let loader = game.loader.as_ref()?;
        let kind = super::LoaderKind::parse(&loader.kind)?;
        if !axlauncher_loader::supported_kinds().any(|supported| supported == kind) {
            return None;
        }
        let version = loader
            .version
            .as_deref()
            .map(str::trim)
            .filter(|version| !version.is_empty())
            .map(str::to_owned);
        Some(Self(
            worker::Target::new(game_version, Some((kind, version))),
            None,
        ))
    }
}

pub(in crate::desktop) struct Preparation<'a> {
    pub data: &'a DataDir,
    pub target: InstallTarget,
    pub options: DownloadOptions,
    pub cause: &'a EventMetadata,
    pub cancellation: InstallCancellation,
    pub stage: Option<&'a StagedMinecraftPack>,
    pub task: &'a TaskStages,
}

pub(in crate::desktop) fn prepare_shared(
    preparation: Preparation<'_>,
    report: impl FnMut(Progress),
) -> Result<String, String> {
    let Preparation {
        data,
        target,
        options,
        cause,
        cancellation,
        stage,
        task,
    } = preparation;
    let workspace = super::lock_active_workspace(data)?;
    let tracking = InstallStages::new(task.clone());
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
        axlauncher_download_spi::DEFAULT_CONCURRENCY,
        java::install_snapshot(data),
    )
    .with_workspace_lock(workspace.as_ref())?;
    let command = match stage {
        Some(stage) => stage.configure(data, command),
        None => Ok(command),
    };
    let result = command.and_then(|command| {
        run_preparation(
            data,
            command,
            options,
            trace,
            cancellation.clone(),
            (&tracking, task),
            report,
        )
    });
    let (result, completed) = preparation_outcome(result, &cancellation, &tracking);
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
    (tracking, task): (&InstallStages, &TaskStages),
    mut report: impl FnMut(Progress),
) -> Result<String, String> {
    on_worker(worker::install_traced(
        Some(trace),
        data,
        command,
        |_| {
            Ok(task
                .stage(tracking.active()?)
                .downloader(&options, data)
                .into_worker())
        },
        cancellation,
        |path, major| java::register_provisioned(data, &path, major),
        |update| {
            tracking.update(&update);
            report_update(update, &mut report);
        },
    ))
    .map_err(|error| error.to_string())?
}

fn report_update(update: worker::Update, report: &mut impl FnMut(Progress)) {
    if let worker::Update::Progress(progress) = update {
        report(progress);
    }
}

fn preparation_outcome(
    result: Result<String, String>,
    cancellation: &InstallCancellation,
    tracking: &InstallStages,
) -> (Result<String, String>, &'static str) {
    if cancellation.is_cancelled() {
        (
            Err("Installation cancelled.".into()),
            metric::INSTALL_CANCELLED,
        )
    } else if result.is_ok() {
        tracking.done();
        (result, metric::INSTALL_READY)
    } else {
        tracking.fail();
        (result, metric::INSTALL_FAILED)
    }
}
