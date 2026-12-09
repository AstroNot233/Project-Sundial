// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::RunReport;
use axlauncher_crash_analysis::{AnalysisInput, Redactor};
use axlauncher_launch::{
    artifacts::{BundleEntry, read_report, read_tail, version_documents},
    plan::Session,
};
use axlauncher_mod_metadata::{FileDigest, ModManifest};
use axlauncher_spi::GameRun;
use axlauncher_spi::LaunchCommand;
use axlauncher_spi::game::RunArtifacts;
use axlauncher_storage::{GameDir, InstanceFiles};
use std::{fmt::Write as _, io::Read, path::Path};

pub(super) fn build(
    version: &str,
    game: &GameDir,
    command: &LaunchCommand,
    run: &GameRun,
    session: &Session,
) -> Result<RunReport, String> {
    let artifacts = run
        .artifacts
        .as_ref()
        .ok_or("run has no diagnostic artifacts")?;
    let mut notices = Vec::new();
    let logs = RunLogs::read(artifacts, &mut notices);
    let (mods, inventory) = inventory(&command.working_directory, &mut notices);
    let analysis = axlauncher_crash_analysis::analyze(&AnalysisInput {
        exit: run.exit,
        termination: run.termination,
        ready: run.ready,
        console: &artifacts.console,
        report: logs.crash.as_deref(),
        hs_err: logs.fatal.as_deref(),
        latest: logs.latest.as_deref(),
        debug: logs.debug.as_deref(),
        mods: &mods,
    });
    let gpu =
        axlauncher_crash_analysis::CrashReport::parse(logs.crash.as_deref().unwrap_or_default())
            .gpu;
    let mut entries = logs.entries(artifacts);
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
        run: run.clone(),
        version: version.to_owned(),
        entries,
        redactor: redactor(session)?,
        notices,
    })
}

fn redactor(session: &Session) -> Result<Redactor, String> {
    let (player, uuid, xuid) = session.diagnostic_identity();
    let host = axlauncher_storage::host_identity();
    let mut secrets = session
        .console_secret()
        .map(str::to_owned)
        .into_iter()
        .collect::<Vec<_>>();
    secrets.extend(host.user_name);
    Redactor::new()
        .and_then(|redactor| redactor.with_identity(player, uuid, xuid))
        .and_then(|redactor| {
            redactor.with_home(
                host.home
                    .as_ref()
                    .map(|home| home.to_string_lossy())
                    .as_deref(),
            )
        })
        .map(|redactor| redactor.with_secrets(secrets))
        .map_err(|error| error.to_string())
}

struct RunLogs {
    crash: Option<String>,
    fatal: Option<String>,
    latest: Option<String>,
    debug: Option<String>,
}

impl RunLogs {
    fn read(artifacts: &RunArtifacts, notices: &mut Vec<String>) -> Self {
        Self {
            crash: read(artifacts.crash_report.as_deref(), read_report, notices),
            fatal: read(artifacts.jvm_fatal_error.as_deref(), read_report, notices),
            latest: read(artifacts.latest_log.as_deref(), read_tail, notices),
            debug: read(artifacts.debug_log.as_deref(), read_tail, notices),
        }
    }

    fn entries(self, artifacts: &RunArtifacts) -> Vec<BundleEntry> {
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
                ("crash-report.txt", self.crash),
                ("hs-err.log", self.fatal),
                ("latest.log", self.latest),
                ("debug.log", self.debug),
            ]
            .into_iter()
            .filter_map(|(name, content)| {
                Some(BundleEntry {
                    name: format!("logs/{name}"),
                    content: content?,
                })
            }),
        );
        entries
    }
}

fn read(
    path: Option<&Path>,
    read_file: fn(&Path, usize) -> std::io::Result<String>,
    notices: &mut Vec<String>,
) -> Option<String> {
    let path = path?;
    match read_file(path, 8 * 1024 * 1024) {
        Ok(text) => Some(text),
        Err(error) => {
            notices.push(format!("{}: {error}", path.display()));
            None
        }
    }
}

fn inventory(directory: &Path, notices: &mut Vec<String>) -> (Vec<ModManifest>, String) {
    let resources =
        match axlauncher_state::profile::scan_kind(directory, axlauncher_domain::ResourceKind::Mod)
        {
            Ok(resources) => resources,
            Err(error) => {
                notices.push(error.to_string());
                return (Vec::new(), String::new());
            }
        };
    let files = InstanceFiles::new(directory);
    let mut mods = Vec::new();
    let mut inventory = String::new();
    for resource in resources.into_iter().take(4096) {
        let Some((manifests, sha1)) = read_mod(&files, &resource.relative_path, notices) else {
            continue;
        };
        let enabled = resource.enabled.unwrap_or(true);
        append_mod(
            &mut inventory,
            &resource.relative_path,
            enabled,
            &manifests,
            &sha1,
        );
        if enabled {
            mods.extend(manifests);
        }
    }
    (mods, inventory)
}

fn read_mod(
    files: &InstanceFiles<'_>,
    path: &str,
    notices: &mut Vec<String>,
) -> Option<(Vec<ModManifest>, String)> {
    match inspect_mod(files, path) {
        Ok(result) => Some(result),
        Err(error) => {
            notices.push(format!("{path}: {error}"));
            None
        }
    }
}

fn append_mod(
    inventory: &mut String,
    path: &str,
    enabled: bool,
    manifests: &[ModManifest],
    sha1: &str,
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
    if let Err(error) = writeln!(
        inventory,
        "{path}\tenabled={enabled}\tsha1={sha1}\t{}",
        <[_]>::join(&identities, ", ")
    ) {
        tracing::warn!(%error, "could not format the diagnostic mod inventory");
    }
}

fn inspect_mod(
    files: &InstanceFiles<'_>,
    relative: &str,
) -> std::io::Result<(Vec<ModManifest>, String)> {
    let path = files.read(relative)?.ok_or(std::io::ErrorKind::NotFound)?;
    let manifests =
        axlauncher_mod_metadata::read_manifest(axlauncher_storage::open_for_read(&path)?)?;
    let mut file = axlauncher_storage::open_for_read(&path)?;
    let mut digest = FileDigest::default();
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    Ok((manifests, digest.finish().sha1))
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
