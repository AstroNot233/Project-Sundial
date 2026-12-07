use axlauncher_domain::memory::{MaximumHeap, MemoryAllocation};
use axlauncher_domain::normalize_game_language;
use axlauncher_launch::HeapPolicy;

use super::{DEFAULT_GAME_LANGUAGE, LaunchJob, LoaderKind};
use crate::desktop::{
    data::DataRoot,
    instance_model::{Instance, LoaderDescriptor},
    settings::SettingsSnapshot,
};

#[cfg(feature = "dev-tools")]
pub use diagnostics::{LaunchPreflight, LaunchQueryError, preflight};

impl LaunchJob {
    pub fn for_data_root(
        data: &DataRoot,
        instance: &Instance,
        player_name: String,
        settings: Option<&SettingsSnapshot>,
    ) -> Option<Self> {
        Self::for_instance(&data.0, instance, player_name, settings)
    }
}

#[cfg(feature = "dev-tools")]
mod diagnostics {
    use std::num::NonZeroU16;
    use std::time::Duration;

    use axlauncher_event::{
        CallbackOptions, EventCategory, EventEnvelope, EventOrigin, EventPayload, EventScope,
        LifecyclePhase,
    };
    use axlauncher_launch::{LaunchCommand, flow::VersionInspection};
    use axlauncher_scheduler_backend::{Reply, SchedulerError};
    use uuid::Uuid;

    use super::LaunchJob;
    use crate::desktop::{accounts::PreviewSession, events::DesktopEvents};

    /// Display-only launch diagnostics. Nothing in this result can start a process.
    pub enum LaunchPreflight {
        Version(Vec<String>),
        Command(Vec<String>),
    }

    #[derive(Debug, thiserror::Error)]
    #[error("{0}")]
    pub struct LaunchQueryError(String);

    impl From<SchedulerError> for LaunchQueryError {
        fn from(error: SchedulerError) -> Self {
            Self(error.to_string())
        }
    }

    #[derive(Clone)]
    struct Preflight {
        job: std::sync::Arc<LaunchJob>,
        identity: Option<PreviewSession>,
    }

    impl EventPayload for Preflight {
        const CATEGORY: EventCategory = EventCategory::Instance;
        const PHASE: LifecyclePhase = LifecyclePhase::Requested;
        const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
    }

    pub fn preflight(
        job: LaunchJob,
        events: &DesktopEvents,
        session: Option<PreviewSession>,
    ) -> Reply<LaunchPreflight, LaunchQueryError> {
        let query = EventEnvelope::new(
            EventScope::Installation(Uuid::new_v4()),
            EventOrigin::User,
            Preflight {
                job: job.into(),
                identity: session,
            },
        );
        events.query(
            query,
            CallbackOptions::new("launch-preflight", 0, Duration::from_secs(30)),
            |query| async move {
                tokio::task::spawn_blocking(move || query.read())
                    .await
                    .map_err(|error| LaunchQueryError(error.to_string()))?
            },
        )
    }

    impl Preflight {
        fn read(self) -> Result<LaunchPreflight, LaunchQueryError> {
            let output = match self.identity {
                Some(session) => self
                    .job
                    .preview(&session.0)
                    .map(command_lines)
                    .map(LaunchPreflight::Command),
                None => self
                    .job
                    .inspect()
                    .map(version_lines)
                    .map(LaunchPreflight::Version),
            };
            output.map_err(|error| LaunchQueryError(error.to_string()))
        }
    }

    fn version_lines(inspection: VersionInspection) -> Vec<String> {
        let version = inspection.version();
        let asset_index = version
            .asset_index
            .as_ref()
            .map_or("None", |index| index.id.as_str());
        let inherited = inspection.parent().unwrap_or("None");
        let java = version
            .java_version
            .as_ref()
            .map_or_else(|| "System default".into(), |java| java.major.to_string());
        vec![
            format!("Version: {} ({})", version.id, version.kind),
            format!("Main class: {}", version.main_class),
            format!("Libraries: {}", version.libraries.len()),
            format!("Client JAR: {}", version.jar_id()),
            format!("Asset index: {asset_index}"),
            format!("Inherits from: {inherited}"),
            format!("Required Java: {java}"),
            format!(
                "Java executable: {}",
                inspection.java().map_or_else(
                    || "No matching runtime found".to_owned(),
                    |path| path.display().to_string()
                )
            ),
        ]
    }

    fn command_lines(command: LaunchCommand) -> Vec<String> {
        let mut lines = vec![
            format!("Program: {}", command.program),
            format!("Working directory: {}", command.working_directory.display()),
            format!("Arguments ({})", command.args.len()),
        ];
        lines.extend(command.args);
        lines.extend(
            command
                .environment
                .into_iter()
                .map(|(name, value)| match value {
                    Some(value) => format!("{name}={value}"),
                    None => format!("{name} (removed)"),
                }),
        );
        lines
    }
}

pub(super) fn preferred_game_language(settings: Option<&SettingsSnapshot>) -> String {
    settings
        .and_then(|settings| normalize_game_language(settings.default_game_language()))
        .filter(|language| !language.is_empty())
        .unwrap_or_else(|| DEFAULT_GAME_LANGUAGE.to_owned())
}

pub(super) fn heap_policy(
    heap: Option<MaximumHeap>,
    loader: Option<&LoaderDescriptor<'_>>,
    settings: Option<&SettingsSnapshot>,
) -> HeapPolicy {
    let preference = heap.map_or_else(
        || settings.map(SettingsSnapshot::memory).unwrap_or_default(),
        MemoryAllocation::Manual,
    );
    let supports_mods = loader
        .and_then(|loader| LoaderKind::parse(loader.kind()))
        .is_some_and(|kind| kind != LoaderKind::OptiFine);
    match preference {
        MemoryAllocation::Automatic => HeapPolicy::Automatic {
            enabled_mods: supports_mods.then_some(0),
        },
        MemoryAllocation::Manual(heap) => HeapPolicy::Manual(heap),
    }
}
