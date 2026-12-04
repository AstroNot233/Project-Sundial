// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::events::{EventScope, EventView};
use axlauncher_core::desktop::{
    downloads::TaskId,
    events::DesktopEvents,
    modpacks::{
        ModpackCancellation, ModpackInstallError, ModpackInstallReply, ModpackInstallResult,
        ModpackProgressEvent, ModpackRequest, ModpackTerminalOutcome,
    },
    settings::DownloadOptions,
};
use axlauncher_ui::{AsyncWindowContext, Context, WeakEntity, Window};

use super::{ManualDownloads, ModpackImport, Progress, State};
use crate::event_subscriptions::{LatestSubscription, subscribe_latest};
use crate::i18n::tr;
use crate::ui_scheduler::submit_window_reply;

impl ModpackImport {
    pub(crate) fn skip_manual_files(
        &mut self,
        id: TaskId,
        options: DownloadOptions,
        events: &DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.owns_pending(id) || self.manual_picker_open(cx) {
            return;
        }
        let State::Preview(preview) = std::mem::replace(&mut self.state, State::Idle) else {
            return;
        };
        let Some(resume) = &preview.pending else {
            self.state = State::Preview(preview);
            return;
        };
        let folder = self.folder_name.read(cx).value().to_string();
        let request = ModpackRequest::skip_manual(resume.clone(), folder, options);
        self.submit_install(preview, request, events, window, cx);
    }

    pub(crate) fn abandon_download(
        &mut self,
        id: TaskId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.owns_pending(id) || self.manual_picker_open(cx) {
            return;
        }
        let State::Preview(preview) = &mut self.state else {
            return;
        };
        drop(preview.pending.take());
        ManualDownloads::replace_pending(&preview.manual, Vec::new(), cx);
        self.error = Some(tr(cx, "modpacks.progress.cancelled").to_owned());
        self.focus_modpack(window, cx);
    }

    fn owns_pending(&self, id: TaskId) -> bool {
        matches!(&self.state, State::Preview(preview) if preview.pending.as_ref().is_some_and(|pending| pending.task_id() == id))
    }

    pub(crate) fn install(
        &mut self,
        data: DataRoot,
        options: DownloadOptions,
        events: &DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let previous = std::mem::replace(&mut self.state, State::Idle);
        let State::Preview(preview) = previous else {
            self.state = previous;
            return;
        };
        let folder = self.folder_name.read(cx).value().to_string();
        let request = match &preview.pending {
            Some(resume) => ModpackRequest::resume(
                resume.clone(),
                folder,
                options,
                preview.manual.read(cx).selected_paths(),
            ),
            None => ModpackRequest::install(
                data,
                preview.pack.clone(),
                preview.selected.clone(),
                preview.auto_download_restricted,
                folder,
                options,
                self.destination.selected(cx),
            ),
        };
        self.submit_install(preview, request, events, window, cx);
    }

    fn submit_install(
        &mut self,
        preview: super::Preview,
        request: ModpackRequest,
        events: &DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let mut cancellation = ModpackCancellation::default();
        let scope = cancellation.scope();
        let updates =
            subscribe_latest::<ModpackProgressEvent>(events, scope, "modpack-install-progress");
        let reply = self.client.submit(request, &mut cancellation);
        let entity = cx.entity().downgrade();
        let async_window = window.to_async(cx);
        let generation = self.generation;
        self.state = State::Installing(preview, Progress::default(), cancellation);
        self.error = None;
        submit_window_reply(
            &self.ui,
            "modpack-install",
            Self::observe_progress(entity, async_window, scope, updates, reply),
            move |view, result, window, cx| {
                view.finish_modpack(generation, result, window, cx);
            },
            window,
            cx,
        );
        cx.notify();
    }

    fn finish_modpack(
        &mut self,
        generation: u64,
        result: Result<ModpackInstallResult, ModpackInstallError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if generation != self.generation {
            return;
        }
        let State::Installing(mut preview, _, _) = std::mem::replace(&mut self.state, State::Idle)
        else {
            return;
        };
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                self.error = Some(error.to_string());
                self.state = State::Preview(preview);
                self.focus_modpack(window, cx);
                return;
            }
        };
        let outcome = result.outcome().clone();
        let (resume, files) = result.into_resume();
        ManualDownloads::replace_pending(&preview.manual, files, cx);
        preview.pending = resume;
        match &outcome {
            ModpackTerminalOutcome::Installed { root_data_packs } => {
                self.root_data_packs = *root_data_packs
            }
            ModpackTerminalOutcome::NeedsFiles { error, .. } => self.error = error.clone(),
            ModpackTerminalOutcome::Failed { reason } => self.error = Some(reason.clone()),
            ModpackTerminalOutcome::Cancelled => {
                self.error = Some(tr(cx, "modpacks.progress.cancelled").to_owned())
            }
        }
        if !matches!(outcome, ModpackTerminalOutcome::Installed { .. }) {
            self.state = State::Preview(preview);
        }
        self.focus_modpack(window, cx);
    }
    async fn observe_progress(
        view: WeakEntity<Self>,
        mut cx: AsyncWindowContext,
        scope: EventScope,
        mut updates: LatestSubscription<EventView<ModpackProgressEvent>>,
        mut reply: ModpackInstallReply,
    ) -> Result<ModpackInstallResult, ModpackInstallError> {
        loop {
            tokio::select! {
                biased;
                result = &mut reply => return result,
                changed = updates.changed() => {
                    if !changed {
                        return reply.await;
                    }
                    let Some(event) = updates.latest() else { continue };
                    let applied = view.update_in(&mut cx, |view, _, cx| {
                        if let State::Installing(_, progress, cancellation) = &mut view.state
                            && cancellation.scope() == scope
                            && progress.update(*event.payload())
                        {
                            cx.notify();
                        }
                    });
                    if applied.is_err() {
                        return reply.await;
                    }
                }
            }
        }
    }
}
