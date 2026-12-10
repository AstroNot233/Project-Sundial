// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::RunReport;
use crate::desktop::launching::LaunchJob;
use axlauncher_content_index::{Cache, ContentPath, ScanFile, Sha1, unix_nanos};
use axlauncher_crash_analysis::{AnalysisInput, Redactor};
use axlauncher_launch::{
    artifacts::{BundleEntry, version_documents},
    plan::Session,
};
use axlauncher_mod_metadata::ModManifest;
use axlauncher_spi::game::GameRun;
use axlauncher_spi::game::LaunchCommand;
use axlauncher_spi::game::RunArtifacts;
use axlauncher_storage::{DiagnosticDirectory, GameDir};
use std::{fmt::Write as _, path::Path};

const MAX_DIAGNOSTIC_MODS: usize = 4096;

pub(super) fn build(
    job: &LaunchJob,
    command: &LaunchCommand,
    run: &GameRun,
    session: &Session,
) -> Result<RunReport, String> {
    let artifacts = run
        .artifacts
        .as_ref()
        .ok_or("run has no diagnostic artifacts")?;
    let mut notices = Vec::new();
    let (mods, inventory) = inventory(job, &command.working_directory, &mut notices);
    let analysis = axlauncher_crash_analysis::analyze(&AnalysisInput {
        exit: run.exit,
        termination: run.termination,
        ready: run.ready,
        console: &artifacts.console,
        report: artifacts.crash_report.as_deref(),
        hs_err: artifacts.jvm_fatal_error.as_deref(),
        latest: artifacts.latest_log.as_deref(),
        debug: artifacts.debug_log.as_deref(),
        mods: &mods,
    });
    let gpu = axlauncher_crash_analysis::CrashReport::parse(
        artifacts.crash_report.as_deref().unwrap_or_default(),
    )
    .gpu;
    let mut entries = log_entries(artifacts);
    let version = job.version_id();
    let game = job.game_tree();
    entries.extend(environment(
        version,
        command,
        run,
        inventory,
        gpu.as_deref(),
    ));
    match version_documents(game, version) {
        Ok(documents) => entries.extend(documents.into_iter().map(|(id, content)| BundleEntry {
            name: format!("versions/{id}.json"),
            content,
        })),
        Err(error) => notices.push(error.to_string()),
    }
    Ok(RunReport {
        analysis,
        termination: run.termination,
        console_log: run.console_log.clone(),
        version: version.to_owned(),
        entries,
        redactor: redactor(session, game, command)?,
        notices,
    })
}

fn redactor(
    session: &Session,
    game: &GameDir,
    command: &LaunchCommand,
) -> Result<Redactor, String> {
    let (player, uuid, xuid) = session.diagnostic_identity();
    let host = axlauncher_storage::host_identity();
    let secrets = session
        .console_secret()
        .map(str::to_owned)
        .into_iter()
        .collect::<Vec<_>>();
    Redactor::new()
        .and_then(|redactor| redactor.with_identity(player, uuid, xuid))
        .and_then(|redactor| redactor.with_user(host.user_name.as_deref()))
        .and_then(|redactor| {
            redactor.with_paths(
                [
                    (command.working_directory.as_path(), "[instance]"),
                    (game.root(), "[game-root]"),
                ]
                .into_iter()
                .chain(host.home.as_deref().map(|home| (home, "[home]"))),
            )
        })
        .map(|redactor| redactor.with_secrets(secrets))
        .map_err(|error| error.to_string())
}

fn log_entries(artifacts: &RunArtifacts) -> Vec<BundleEntry> {
    let console = artifacts
        .console
        .iter()
        .map(|record| format!("[{:?}] {}\n", record.stream, record.text))
        .collect();
    let mut entries = vec![BundleEntry {
        name: "logs/console.log".to_owned(),
        content: console,
    }];
    entries.extend(
        [
            ("crash-report.txt", &artifacts.crash_report),
            ("hs-err.log", &artifacts.jvm_fatal_error),
            ("latest.log", &artifacts.latest_log),
            ("debug.log", &artifacts.debug_log),
        ]
        .into_iter()
        .filter_map(|(name, content)| {
            Some(BundleEntry {
                name: format!("logs/{name}"),
                content: content.as_ref()?.clone(),
            })
        }),
    );
    entries
}

fn inventory(
    job: &LaunchJob,
    directory: &Path,
    notices: &mut Vec<String>,
) -> (Vec<ModManifest>, String) {
    let resources =
        match axlauncher_state::profile::scan_kind(directory, axlauncher_domain::ResourceKind::Mod)
        {
            Ok(resources) => resources,
            Err(error) => {
                notices.push(error.to_string());
                return (Vec::new(), String::new());
            }
        };
    let files = DiagnosticDirectory::open(directory);
    if let Err(error) = &files {
        notices.push(error.to_string());
    }
    let cache = job
        .diagnostic_cache()
        .inspect_err(|error| notices.push(error.to_string()))
        .ok()
        .flatten();
    let mut mods = Vec::new();
    let mut inventory = String::new();
    for resource in resources.into_iter().take(MAX_DIAGNOSTIC_MODS) {
        let enabled = resource.enabled.unwrap_or(true);
        let manifests = files.as_ref().ok().map_or_else(Vec::new, |files| {
            read_mod(files, &resource.relative_path, notices)
        });
        let sha1 = cache
            .as_ref()
            .and_then(|cache| cached_sha1(&resource, cache));
        append_mod(
            &mut inventory,
            &resource.relative_path,
            enabled,
            &manifests,
            sha1.as_ref(),
        );
        if enabled {
            mods.extend(manifests);
        }
    }
    (mods, inventory)
}

fn cached_sha1(resource: &axlauncher_state::profile::Resource, cache: &Cache) -> Option<Sha1> {
    let path = ContentPath::new(resource.relative_path.clone()).ok()?;
    let modified = resource.modified.and_then(unix_nanos)?;
    ScanFile::new(path, resource.size_bytes?, Some(modified), None).cached_hash(cache)
}

fn read_mod(
    files: &DiagnosticDirectory,
    path: &str,
    notices: &mut Vec<String>,
) -> Vec<ModManifest> {
    match files
        .file(Path::new(path))
        .and_then(axlauncher_mod_metadata::read_manifest)
    {
        Ok(result) => result,
        Err(error) => {
            notices.push(format!("{path}: {error}"));
            Vec::new()
        }
    }
}

fn append_mod(
    inventory: &mut String,
    path: &str,
    enabled: bool,
    manifests: &[ModManifest],
    sha1: Option<&Sha1>,
) {
    let identities = manifests
        .iter()
        .map(|manifest| {
            format!(
                "{} {}",
                manifest.id,
                manifest.version.as_deref().unwrap_or("?")
            )
        })
        .collect::<Vec<_>>();
    let sha1 = sha1.map_or("unknown", Sha1::as_str);
    if let Err(error) = writeln!(
        inventory,
        "{path}\tenabled={enabled}\tsha1={sha1}\t{}",
        <[_]>::join(&identities, ", ")
    ) {
        tracing::warn!(%error, "could not format the diagnostic mod inventory");
    }
}

fn environment(
    version: &str,
    command: &LaunchCommand,
    run: &GameRun,
    inventory: String,
    gpu: Option<&str>,
) -> Vec<BundleEntry> {
    vec![
        BundleEntry {
            name: "instance.txt".to_owned(),
            content: format!("Minecraft {version}\n{inventory}"),
        },
        BundleEntry {
            name: "launch-command.txt".to_owned(),
            content: command_text(command),
        },
        BundleEntry {
            name: "environment.txt".to_owned(),
            content: environment_text(command, gpu),
        },
        BundleEntry {
            name: "run.json".to_owned(),
            content: serde_json::json!({
                "termination": format!("{:?}", run.termination),
                "code": run.exit.code,
                "signal": run.exit.signal,
                "ready": run.ready,
                "durationSeconds": run.artifacts.as_ref()
                    .and_then(|artifacts| artifacts.started.elapsed().ok())
                    .map(|duration| duration.as_secs_f64()),
            })
            .to_string(),
        },
    ]
}

fn environment_text(command: &LaunchCommand, gpu: Option<&str>) -> String {
    let java = axlauncher_launch::JavaRuntime::inspect(Path::new(&command.program));
    let java_version = java.as_ref().map(|runtime| {
        format!(
            "{} {}",
            runtime.vendor().unwrap_or_default(),
            runtime.full_version()
        )
    });
    let heap = command
        .args
        .iter()
        .find_map(|argument| argument.strip_prefix("-Xmx"));
    format!(
        "OS {} {}\nCPU {}\nRAM {} bytes\nJava {}\nJava version {}\nGPU {}\nAllocated memory {}",
        std::env::consts::OS,
        std::env::consts::ARCH,
        axlauncher_storage::processor_name().unwrap_or_default(),
        axlauncher_storage::PhysicalMemory::read().total_bytes(),
        command.program,
        java_version.as_deref().unwrap_or("unknown"),
        gpu.unwrap_or("unknown"),
        heap.unwrap_or("unknown"),
    )
}

fn command_text(command: &LaunchCommand) -> String {
    let arguments = std::iter::once(command.program.as_str())
        .chain(command.args.iter().map(String::as_str))
        .collect::<Vec<_>>();
    <[_]>::join(&arguments, "\n")
}
