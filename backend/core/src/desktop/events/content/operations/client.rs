// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;

use axlauncher_event::EventBus;

use crate::desktop::{data::DataRoot, events::DesktopEvents};

use super::super::{ContentInstance, ContentTasks, DesktopContent};
use super::{
    ContentPipeline,
    command::{CONTENT_HANDLER, ContentHandler},
    finalize::ContentFinalizer,
};

/// Binds desktop content operations to the current launcher data root.
#[derive(Clone)]
pub struct ContentClient {
    bus: EventBus,
    tasks: Arc<ContentTasks>,
    pipeline: ContentPipeline,
    plan_events: DesktopEvents,
}

impl ContentClient {
    pub(crate) fn new(events: &DesktopEvents) -> Self {
        let (bus, tasks, downloads) = events.content_context();
        let pipeline = events.command_pipeline(
            ContentFinalizer::new(events.clone(), bus.clone(), Arc::clone(&tasks)),
            CONTENT_HANDLER,
            ContentHandler::new(Arc::clone(&tasks), downloads),
        );
        Self {
            bus,
            tasks,
            pipeline,
            plan_events: events.clone(),
        }
    }

    pub fn bind(&self, data: impl Into<DataRoot>) -> DesktopContent {
        DesktopContent {
            data: data.into().0,
            bus: self.bus.clone(),
            tasks: Arc::clone(&self.tasks),
            pipeline: self.pipeline.clone(),
            plan_events: self.plan_events.clone(),
        }
    }

    pub(in crate::desktop) fn start_maintenance(
        &self,
        data: axlauncher_storage::DataDir,
        discover: fn(&axlauncher_storage::DataDir) -> Vec<ContentInstance>,
    ) {
        self.tasks
            .start_maintenance(self.bus.clone(), data, discover);
    }
}
