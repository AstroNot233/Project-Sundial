// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;

use axlauncher_event::EventBus;
use axlauncher_scheduler_backend::Pipeline;

use crate::desktop::{data::DataRoot, events::DesktopEvents};

use super::{
    ContentTasks, DesktopContent,
    command::{CONTENT_HANDLER, ContentCommand, ContentHandler},
    finalize::ContentFinalizer,
};

/// Binds desktop content operations to the current launcher data root.
#[derive(Clone)]
pub struct ContentClient {
    bus: EventBus,
    tasks: Arc<ContentTasks>,
    pipeline: Pipeline<ContentCommand, ContentFinalizer>,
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
        }
    }

    pub fn bind(&self, data: impl Into<DataRoot>) -> DesktopContent {
        DesktopContent {
            data: data.into().0,
            bus: self.bus.clone(),
            tasks: Arc::clone(&self.tasks),
            pipeline: self.pipeline.clone(),
        }
    }
}
