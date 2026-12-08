// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::rc::Rc;

use axlauncher_core::desktop::{
    bootstrap::DataRoot,
    modpacks::{ModpackClient, ModpackInspectView, ModpackRequest},
    settings::SettingsSnapshot,
};
use axlauncher_scheduler::UiKey;
use axlauncher_ui::{
    App, Button, Context, Entity, NotificationType, WeakEntity, Window, WindowExt, quiet_toast,
    secondary_button,
};

use crate::file_picker::choose_file;
use crate::i18n::{interpolate, tr};
use crate::modpacks::attempts::{AttemptAction, AttemptOrigin};
use crate::modpacks::{
    attempts::ModpackAttempts,
    import::{ImportRequest, open_import},
};
use crate::panel::RootView;
use crate::ui_scheduler::submit_latest_window_reply;

const INSPECT_LOCAL: UiKey = "inspect-local-modpack";

impl RootView {
    pub(in crate::panel) fn sync_modpack_root(
        &mut self,
        same_data: bool,
        cx: &mut Context<'_, Self>,
    ) {
        if !same_data {
            self.pack_checks.clear();
            self.modpack_attempts.update(cx, ModpackAttempts::clear);
        }
    }

    pub(in crate::panel) fn import_modpack_button(&self, cx: &Context<'_, Self>) -> Button {
        secondary_button("instances-import-modpack", self.paths.is_none(), cx)
            .label(tr(cx, "modpacks.import"))
            .on_click(cx.listener(|view, _, window, cx| view.inspect_local_pack(window, cx)))
    }

    fn inspect_local_pack(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(data) = self.paths.clone() else {
            return;
        };
        let selection = choose_file(tr(cx, "modpacks.choose-archive"), cx);
        let inspector = self.modpack_attempts.read(cx).inspector();
        let reply = inspect_selection(selection, inspector);
        submit_latest_window_reply(
            &self.ui,
            INSPECT_LOCAL,
            reply,
            move |view, outcome, window, cx| view.show_local_pack(&data, outcome, window, cx),
            window,
            cx,
        );
    }

    fn show_local_pack(
        &self,
        data: &DataRoot,
        outcome: Result<Option<ModpackInspectView>, String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self
            .paths
            .as_ref()
            .is_none_or(|current| !current.same_content_scope(data))
        {
            return;
        }
        let pack = match outcome {
            Ok(Some(pack)) => pack,
            Ok(None) => return,
            Err(error) => {
                let message = interpolate(
                    tr(cx, "modpack-toast.inspect-failed"),
                    &[("reason", &error)],
                );
                window.push_notification(quiet_toast(NotificationType::Error, message, cx), cx);
                return;
            }
        };
        let (roots, folders) = self.pack_destinations();
        let view = cx.entity().downgrade();
        let data = data.clone();
        let submit = Rc::new(move |request, window: &mut Window, cx: &mut App| {
            Self::submit_local(&view, &data, request, window, cx)
        });
        open_import(pack, roots, folders, submit, window, cx);
    }

    fn install_local_pack(
        &self,
        data: &DataRoot,
        import: ImportRequest,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self
            .paths
            .as_ref()
            .is_none_or(|current| !current.same_content_scope(data))
        {
            return;
        }
        let name = import.pack.name().to_owned();
        let request = ModpackRequest::install(
            data.clone(),
            import.pack,
            import.options,
            import.automatic,
            import.folder,
            SettingsSnapshot::download_options(self.settings.as_ref()),
            import.destination,
        );
        self.modpack_attempts.update(cx, |attempts, cx| {
            attempts.submit(
                Some(AttemptOrigin::Local(name.clone())),
                request,
                &self.events,
                cx,
            )
        });
        let message = interpolate(tr(cx, "modpack-toast.started"), &[("name", &name)]);
        window.push_notification(quiet_toast(NotificationType::Info, message, cx), cx);
    }

    pub(in crate::panel) fn modpack_download_action(
        &mut self,
        _: &Entity<crate::panel::downloads::DownloadsPanel>,
        action: &crate::panel::downloads::ManualAction,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        use crate::panel::downloads::ManualAction;
        let options = SettingsSnapshot::download_options(self.settings.as_ref());
        let (ManualAction::Skip(id)
        | ManualAction::Abandon(id)
        | ManualAction::ChooseOptions(id)
        | ManualAction::Review(id)
        | ManualAction::OpenManual(id)
        | ManualAction::Retry(id)) = *action;
        let Some(key) = self.modpack_attempts.read(cx).by_task(id) else {
            return;
        };
        if matches!(action, ManualAction::ChooseOptions(_)) {
            self.open_pack_options(key, window, cx);
            return;
        }
        if matches!(action, ManualAction::OpenManual(_)) {
            self.open_pack_files(key, window, cx);
            return;
        }
        if matches!(action, ManualAction::Review(_)) {
            self.open_pack_review(key, window, cx);
            return;
        }
        self.modpack_attempts
            .update(cx, |attempts, cx| match *action {
                ManualAction::Skip(_) => {
                    attempts.act(key, AttemptAction::SkipFiles, options, &self.events, cx)
                }
                ManualAction::Abandon(_) => {
                    attempts.act(key, AttemptAction::Abandon, options, &self.events, cx)
                }
                ManualAction::Retry(_) => {
                    attempts.act(key, AttemptAction::ContinueFiles, options, &self.events, cx)
                }
                ManualAction::ChooseOptions(_)
                | ManualAction::OpenManual(_)
                | ManualAction::Review(_) => (),
            });
    }

    fn submit_local(
        view: &WeakEntity<Self>,
        data: &DataRoot,
        request: ImportRequest,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Err(error) = view.update(cx, |view, cx| {
            view.install_local_pack(data, request, window, cx)
        }) {
            tracing::debug!(%error, "modpack import arrived after the root view closed");
        }
    }
}

async fn inspect_selection(
    selection: impl Future<Output = Result<Option<std::path::PathBuf>, String>>,
    inspector: ModpackClient,
) -> Result<Option<ModpackInspectView>, String> {
    let Some(path) = selection.await? else {
        return Ok(None);
    };
    inspector
        .inspect(path)
        .await
        .map(Some)
        .map_err(|error| error.to_string())
}
