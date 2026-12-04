// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The launcher-wide heap preference and its editor.

use std::rc::{Rc, Weak};

use axlauncher_core::desktop::settings::{
    GlobalHeap, MaximumHeap, MemoryAllocation, SettingsCommandError,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Button, Context, Disableable, GroupBox, IntoElement, Label,
    WeakEntity, Window, h_flex,
};
use futures::channel::oneshot;

use crate::i18n::{interpolate, tr};

use super::super::RootView;
use super::super::memory_edits::{MemoryCancel, MemorySave, MemoryScope};

mod editor;
pub(in crate::panel) use editor::{MemoryEditorTarget, open as open_editor};

impl RootView {
    pub(in crate::panel) fn render_memory(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let mode = self.settings.as_ref().map(|settings| settings.memory());
        let button = Button::new("configure-global-memory")
            .label(tr(cx, "settings.memory.configure"))
            .disabled(self.settings_readonly())
            .on_click(cx.listener(|view, _, window, cx| view.open_global_memory(window, cx)));
        GroupBox::new()
            .id("global-memory")
            .title(
                Label::new(tr(cx, "settings.memory.title"))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground),
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(Label::new(global_label(mode, cx)))
                    .child(button),
            )
            .into_any_element()
    }

    fn open_global_memory(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.settings_readonly() {
            return;
        }
        let Some(settings) = self.settings.as_ref() else {
            return;
        };
        let scope = self.memory_edits.scope();
        let view = cx.weak_entity();
        let expected = settings.memory();
        let saved = settings.memory().manual_heap();
        open_editor(
            MemoryEditorTarget::Global,
            saved,
            MaximumHeap::default(),
            settings.physical_memory_mib(),
            window,
            cx,
            move |heap, window, cx| {
                Self::start_global_memory_edit(&view, scope.clone(), expected, heap, window, cx)
            },
        );
    }

    fn start_global_memory_edit(
        view: &WeakEntity<Self>,
        scope: MemoryScope,
        expected: MemoryAllocation,
        heap: Option<MaximumHeap>,
        window: &Window,
        cx: &mut App,
    ) -> Result<MemorySave, String> {
        view.update(cx, |view, cx| {
            view.commit_global_memory_edit(scope, expected, heap, window, cx)
        })
        .map_err(|error| error.to_string())?
    }

    fn commit_global_memory_edit(
        &mut self,
        scope: MemoryScope,
        expected: MemoryAllocation,
        heap: Option<MaximumHeap>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<MemorySave, String> {
        if self.settings_readonly() || !scope.matches(&self.memory_edits.scope()) {
            return Err(tr(cx, "settings.memory.editor.location-changed").into());
        }
        let location_changed = tr(cx, "settings.memory.editor.location-changed");
        let client = self.settings_client.as_ref().ok_or(location_changed)?;
        let choice = heap.map_or(GlobalHeap::Automatic, |heap| {
            GlobalHeap::ManualMib(heap.mib())
        });
        let (reply, cancellation) = client.submit_global_heap(expected, choice);
        let cancel: MemoryCancel = Rc::new(move || cancellation.cancel());
        let active = self.memory_edits.begin(&cancel);
        let (finished, result) = oneshot::channel();
        self.submit_settings(
            "settings.global-heap",
            reply,
            move |view, reply, _, _| {
                view.finish_global_memory_edit(&scope, &active, reply, finished, location_changed);
            },
            window,
            cx,
        );
        let save =
            cx.spawn(async move |_, _| result.await.map_err(|_| location_changed.to_owned())?);
        Ok((save, cancel))
    }

    fn finish_global_memory_edit(
        &self,
        scope: &MemoryScope,
        active: &Weak<dyn Fn()>,
        reply: Result<(), SettingsCommandError>,
        finished: oneshot::Sender<Result<(), String>>,
        location_changed: &str,
    ) {
        let feedback = if self.memory_edits.accepts(scope, active) {
            reply.map_err(|error| error.to_string())
        } else {
            Err(location_changed.into())
        };
        if finished.send(feedback).is_err() {
            tracing::debug!("global heap reply arrived after the editor closed");
        }
    }
}

fn global_label(mode: Option<MemoryAllocation>, cx: &axlauncher_ui::App) -> String {
    match mode {
        Some(MemoryAllocation::Automatic) => tr(cx, "settings.memory.automatic-allocation").into(),
        Some(MemoryAllocation::Manual(heap)) => interpolate(
            tr(cx, "settings.memory.maximum"),
            &[("heap", &heap.mib().to_string())],
        ),
        None => tr(cx, "settings.memory.unavailable").into(),
    }
}
