// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Core's bridge from the backend scheduler to a command finalizer.

use axlauncher_event::CallbackOptions;
use axlauncher_scheduler_backend::{BackendScheduler, Command, Finalizer, Handler, Pipeline};

/// Builds one command pipeline on the backend scheduler instance.
pub(super) fn command_pipeline<C, F>(
    scheduler: &BackendScheduler,
    finalizer: F,
    options: CallbackOptions,
    handler: impl Handler<C>,
) -> Pipeline<C, F>
where
    C: Command,
    F: Finalizer<C>,
{
    Pipeline::builder(scheduler, finalizer)
        .handler(options, handler)
        .build()
}
