// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;

use axlauncher_event::EventBus;

use crate::desktop::{data::DataRoot, downloads::DownloadCenter, events::DesktopEvents};

use super::{ContentTasks, DesktopContent};

/// Binds desktop content operations to the current launcher data root.
#[derive(Clone)]
pub struct ContentClient {
    bus: EventBus,
    tasks: Arc<ContentTasks>,
    downloads: DownloadCenter,
}

impl ContentClient {
    pub(crate) fn new(events: &DesktopEvents) -> Self {
        let (bus, tasks, downloads) = events.content_context();
        Self {
            bus,
            tasks,
            downloads,
        }
    }

    pub fn bind(&self, data: impl Into<DataRoot>) -> DesktopContent {
        DesktopContent {
            data: data.into().0,
            bus: self.bus.clone(),
            tasks: Arc::clone(&self.tasks),
            downloads: self.downloads.clone(),
        }
    }
}
