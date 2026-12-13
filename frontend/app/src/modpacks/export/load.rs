// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Refreshes the instance's content once, then reads the export snapshot.

use std::rc::Rc;

use axlauncher_core::desktop::content::{
    ContentInstance, ContentRefreshEvent, ContentRefreshTerminal, ContentStage, RefreshError,
    RefreshMode, RefreshOutcome, RefreshTicket, RemoteCoverage,
};
use axlauncher_core::desktop::events::{EventView, ScopedSubscription};
use axlauncher_core::desktop::modpacks::{
    ModpackExportError, ModpackExportFormat, ModpackExportSnapshot,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, App, AsyncApp, Context, NoteTone, ProgressState, WeakEntity, cart_note,
    quiet_progress, secondary_button, v_flex,
};
use tokio::sync::mpsc;

use super::{ExportDialog, selection::ExportDraft};
use crate::event_subscriptions::{LatestSubscription, subscribe_event, subscribe_latest};
use crate::i18n::{interpolate, tr};

/// How far the dialog is from a usable snapshot.
#[derive(Default)]
pub(super) enum Load {
    #[default]
    Starting,
    Refreshing(Option<ContentRefreshEvent>),
    Reading,
    Ready(Rc<ModpackExportSnapshot>),
    Failed(String),
}

impl Load {
    pub(super) fn is_ready(&self) -> bool {
        matches!(self, Self::Ready(_))
    }
}

pub(super) enum RefreshNotice {
    Incomplete,
    CurseForge,
    Admission(RefreshError),
}

impl RefreshNotice {
    pub(super) fn from_outcome(outcome: Option<RefreshOutcome>) -> Option<Self> {
        match outcome {
            Some(RefreshOutcome::Completed(
                RemoteCoverage::Complete | RemoteCoverage::Modrinth,
            )) => None,
            Some(RefreshOutcome::Completed(RemoteCoverage::CurseForgeSkipped)) => {
                Some(Self::CurseForge)
            }
            _ => Some(Self::Incomplete),
        }
    }

    pub(super) fn text(&self, format: ModpackExportFormat, cx: &App) -> Option<String> {
        match self {
            Self::Admission(error) => Some(error.to_string()),
            Self::CurseForge if format == ModpackExportFormat::Modrinth => None,
            _ => Some(tr(cx, "instance-export.refresh-incomplete").to_owned()),
        }
    }
}

type Terminals = mpsc::Receiver<EventView<ContentRefreshTerminal>>;

impl ExportDialog {
    pub(super) fn start_load(&mut self, cx: &mut Context<'_, Self>) {
        self.refresh_notice = None;
        let Some(content) = self.instance.content_instance() else {
            self.read_snapshot(cx);
            return;
        };
        let service = &self.services.content;
        let ticket = match service.refresh(&content, RefreshMode::Normal) {
            Err(RefreshError::Busy) => service.running(&content).ok_or(RefreshError::Busy),
            result => result,
        };
        match ticket {
            Ok(ticket) => self.watch_refresh(&content, ticket, cx),
            Err(error) => {
                self.refresh_notice = Some(RefreshNotice::Admission(error));
                self.read_snapshot(cx);
            }
        }
    }

    fn watch_refresh(
        &mut self,
        content: &ContentInstance,
        ticket: RefreshTicket,
        cx: &mut Context<'_, Self>,
    ) {
        let events = &self.services.events;
        let (registration, mut terminals) = subscribe_event::<ContentRefreshTerminal>(
            events,
            ticket.terminal,
            "instance-export-refresh",
        );
        let scope = self.services.content.scope(content);
        let samples =
            subscribe_latest::<ContentRefreshEvent>(events, scope, "instance-export-samples");
        // The refresh may have settled before the subscription was registered.
        if self.services.content.running(content) != Some(ticket) {
            let terminal = terminals
                .try_recv()
                .ok()
                .map(|terminal| *terminal.payload());
            self.refresh_settled(terminal, cx);
            return;
        }
        self.load = Load::Refreshing(None);
        self._loading = Some(cx.spawn(async move |view, cx| {
            let terminal = Self::follow_refresh(&view, ticket, registration, terminals, samples, cx).await;
            view.update(cx, |dialog, cx| dialog.refresh_settled(terminal, cx))
                .unwrap_or_else(|error| tracing::debug!(%error, "the export dialog closed during its content refresh"));
        }));
        Self::changed(cx);
    }

    fn refresh_sample(&mut self, sample: ContentRefreshEvent, cx: &mut Context<'_, Self>) {
        if let Load::Refreshing(progress) = &mut self.load {
            *progress = Some(sample);
            Self::changed(cx);
        }
    }

    fn refresh_settled(
        &mut self,
        terminal: Option<ContentRefreshTerminal>,
        cx: &mut Context<'_, Self>,
    ) {
        self.refresh_notice = RefreshNotice::from_outcome(terminal.map(|event| event.outcome));
        self.read_snapshot(cx);
    }

    fn read_snapshot(&mut self, cx: &mut Context<'_, Self>) {
        self.load = Load::Reading;
        let reply = self
            .services
            .modpacks
            .export_snapshot(self.services.data.clone(), self.instance.clone());
        self._loading = Some(cx.spawn(async move |view, cx| {
            let result = reply.await;
            view.update(cx, |dialog, cx| dialog.snapshot_read(result, cx))
                .unwrap_or_else(|error| tracing::debug!(%error, "the export dialog closed before its snapshot arrived"));
        }));
        Self::changed(cx);
    }

    pub(super) fn snapshot_read(
        &mut self,
        result: Result<ModpackExportSnapshot, ModpackExportError>,
        cx: &mut Context<'_, Self>,
    ) {
        self.load = match result {
            Ok(snapshot) => {
                self.draft = ExportDraft::new(&snapshot);
                Load::Ready(Rc::new(snapshot))
            }
            Err(error) => Load::Failed(error.to_string()),
        };
        self._loading = None;
        Self::changed(cx);
    }

    pub(super) fn loading_view(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        if let Load::Failed(error) = &self.load {
            let retry = secondary_button("instance-export-retry", false, cx)
                .label(tr(cx, "instance-export.retry"))
                .on_click(cx.listener(|dialog, _, _, cx| dialog.start_load(cx)));
            return v_flex()
                .gap_3()
                .items_start()
                .child(cart_note(
                    tr(cx, "instance-export.load-failed"),
                    NoteTone::Danger,
                    None,
                    cx,
                ))
                .child(cart_note(error.clone(), NoteTone::Muted, None, cx))
                .child(retry)
                .into_any_element();
        }
        let (label, state) = self.loading_status(cx);
        v_flex()
            .gap_3()
            .child(cart_note(label.clone(), NoteTone::Muted, None, cx))
            .child(quiet_progress("instance-export-loading", label, state, cx))
            .child(cart_note(
                tr(cx, "instance-export.refresh-hint"),
                NoteTone::Muted,
                None,
                cx,
            ))
            .into_any_element()
    }

    fn loading_status(&self, cx: &Context<'_, Self>) -> (String, ProgressState) {
        let Load::Refreshing(Some(sample)) = &self.load else {
            let key = match self.load {
                Load::Reading => "instance-export.reading",
                _ => "instance-export.refresh-queued",
            };
            return (tr(cx, key).to_owned(), ProgressState::Indeterminate);
        };
        let (key, done) = match sample.stage {
            ContentStage::Queued => ("instance-export.refresh-queued", None),
            ContentStage::Scanning => ("instance-export.refresh-scanning", None),
            ContentStage::Hashing => ("instance-export.refresh-hashing", Some(sample.hashed)),
            ContentStage::Resolving => ("instance-export.refresh-resolving", Some(sample.resolved)),
            ContentStage::Finishing => ("instance-export.refresh-finishing", None),
        };
        let total = sample.files.to_string();
        let label = interpolate(
            tr(cx, key),
            &[
                ("done", &done.unwrap_or_default().to_string()),
                ("total", &total),
            ],
        );
        let state = match done {
            Some(done) if sample.files > 0 => {
                ProgressState::Determinate(done as f32 * 100. / sample.files as f32)
            }
            _ => ProgressState::Indeterminate,
        };
        (label, state)
    }

    /// Forwards refresh samples until the refresh's terminal arrives.
    async fn follow_refresh(
        view: &WeakEntity<Self>,
        ticket: RefreshTicket,
        _registration: ScopedSubscription,
        mut terminals: Terminals,
        mut samples: LatestSubscription<EventView<ContentRefreshEvent>>,
        cx: &mut AsyncApp,
    ) -> Option<ContentRefreshTerminal> {
        loop {
            tokio::select! {
                biased;
                terminal = terminals.recv() => return terminal.map(|event| *event.payload()),
                changed = samples.changed() => {
                    if !changed {
                        return terminals.recv().await.map(|event| *event.payload());
                    }
                    let sample = samples
                        .latest()
                        .map(|event| *event.payload())
                        .filter(|sample| sample.terminal == ticket.terminal);
                    if let Some(sample) = sample
                        && view.update(cx, |dialog, cx| dialog.refresh_sample(sample, cx)).is_err()
                    {
                        return None;
                    }
                }
            }
        }
    }
}
