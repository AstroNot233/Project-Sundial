// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The frontend's scheduler role instance over GPUI's foreground executor.

use axlauncher_scheduler::{FrontendScheduler, UiKey};
use axlauncher_ui::{App, AsyncWindowContext, Context, WeakEntity, Window};
use futures::task::SpawnError;

struct ForegroundSpawner(axlauncher_ui::ForegroundExecutor);

impl futures::task::LocalSpawn for ForegroundSpawner {
    fn spawn_local_obj(
        &self,
        future: futures::task::LocalFutureObj<'static, ()>,
    ) -> Result<(), SpawnError> {
        self.0.spawn(future).detach();
        Ok(())
    }
}

/// Builds the frontend role instance for this application.
pub(crate) fn ui_scheduler(cx: &App) -> FrontendScheduler {
    FrontendScheduler::new(ForegroundSpawner(cx.foreground_executor().clone()))
}

pub(crate) fn submit_window_reply<View: 'static, Output: 'static>(
    ui: &FrontendScheduler,
    key: UiKey,
    reply: impl Future<Output = Output> + 'static,
    apply: impl FnOnce(&mut View, Output, &mut Window, &mut Context<'_, View>) + 'static,
    window: &Window,
    cx: &mut Context<'_, View>,
) {
    let view = cx.entity().downgrade();
    let mut window = window.to_async(cx);
    ui.submit_reliable(key, reply, move |result| {
        apply_window_reply(view, &mut window, key, result, apply);
    });
}

pub(crate) fn submit_latest_window_reply<View: 'static, Output: 'static>(
    ui: &FrontendScheduler,
    key: UiKey,
    reply: impl Future<Output = Output> + 'static,
    apply: impl FnOnce(&mut View, Output, &mut Window, &mut Context<'_, View>) + 'static,
    window: &Window,
    cx: &mut Context<'_, View>,
) {
    let view = cx.entity().downgrade();
    let mut window = window.to_async(cx);
    ui.submit(key, reply, move |result| {
        apply_window_reply(view, &mut window, key, result, apply);
    });
}

fn apply_window_reply<View: 'static, Output>(
    view: WeakEntity<View>,
    window: &mut AsyncWindowContext,
    key: UiKey,
    result: Output,
    apply: impl FnOnce(&mut View, Output, &mut Window, &mut Context<'_, View>),
) {
    let rendered = view.update_in(window, |view, window, cx| {
        apply(view, result, window, cx);
        cx.notify();
    });
    if rendered.is_err() {
        tracing::debug!(key, "scheduler reply arrived after its view closed");
    }
}
