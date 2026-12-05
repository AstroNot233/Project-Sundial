// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::feedback::{
    finish_reveal, notify_error, operation_error, report_backup, report_required, switch_error,
    warning_text,
};

use std::{collections::BTreeSet, fmt::Write as _};

use axlauncher_core::desktop::content::{
    ContentInstance, ContentOperation, ContentOutput, ContentRemoval, ContentSelection,
    OperationError, RemovalOutcome, RemovalReport, SwitchOutcome, SwitchReport, UpgradeReport,
    VersionRef,
};
use axlauncher_ui::{
    App, AppContext, AsyncWindowContext, Button, ButtonVariants, Context, DialogFooter,
    Notification, ParentElement, WeakEntity, Window, WindowExt,
};

use crate::i18n::{interpolate, tr};

use super::{ContentFeedback, ContentIndexDebug};

#[derive(Clone)]
enum Command {
    Remove(ContentRemoval, Vec<ContentSelection>),
    Upgrade(Vec<ContentSelection>),
}

impl ContentIndexDebug {
    pub(super) fn mutation_disabled(&self) -> bool {
        self.disabled() || self.working || self.files_busy
    }

    pub(super) fn confirm_removal(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.mutation_disabled() || self.selected.is_empty() {
            return;
        }
        let entries: Vec<_> = self.selected.items(&self.entries).collect();
        let required: BTreeSet<_> = entries
            .iter()
            .flat_map(|entry| &entry.required_by)
            .filter(|path| !self.selected.contains(path))
            .map(String::as_str)
            .collect();
        let warning = warning_text(cx, "content-index.required-by", required.into_iter());
        let selections = entries.into_iter().map(ContentSelection::from).collect();
        self.confirm(
            Command::Remove(ContentRemoval::Recycle, selections),
            warning,
            window,
            cx,
        );
    }

    pub(super) fn confirm_upgrade(
        &self,
        selected: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let items = self.upgrades(selected);
        if !self.mutation_disabled() && !items.is_empty() {
            self.confirm(Command::Upgrade(items), None, window, cx);
        }
    }

    fn confirm(
        &self,
        command: Command,
        warning: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((_, instance)) = self.selection() else {
            return;
        };
        let instance = instance.clone();
        let panel = cx.weak_entity();
        let (title, action, body, count) = command.labels();
        let title = interpolate(tr(cx, title), &[("files", &count.to_string())]);
        let mut description = tr(cx, body).to_owned();
        if let Some(warning) = warning {
            let _ = write!(description, "\n\n{warning}");
        }
        if self.modpack {
            let _ = write!(
                description,
                "\n\n{}",
                tr(cx, "content-index.modpack-warning")
            );
        }
        let label = tr(cx, action);
        window.open_alert_dialog(cx, move |dialog, _, cx| {
            let cancel = Button::new("content-index-cancel-action")
                .label(tr(cx, "content-index.cancel"))
                .on_click(|_, window, cx| window.close_dialog(cx));
            let execute = Self::confirm_button(label, &command, &instance, &panel);
            dialog
                .title(title.clone())
                .description(description.clone())
                .on_ok(|_, _, _| false)
                .footer(DialogFooter::new().child(cancel).child(execute))
        });
    }

    fn execute(
        &mut self,
        instance: &ContentInstance,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.instance.as_ref() != Some(instance) || self.mutation_disabled() {
            self.explain_block(window, cx);
            return;
        }
        let Some((service, _)) = self.selection() else {
            return;
        };
        match command {
            Command::Remove(removal, items) => {
                self.submit_remove(instance, removal, items, window, cx);
            }
            Command::Upgrade(items) => {
                let work = service.upgrade(instance, items);
                self.watch_operation(work, window, cx, Self::upgraded);
            }
        }
    }

    fn submit_remove(
        &mut self,
        instance: &ContentInstance,
        removal: ContentRemoval,
        items: Vec<ContentSelection>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((service, _)) = self.selection() else {
            return;
        };
        let work = service.remove(instance, items.clone(), removal);
        self.watch_operation(work, window, cx, move |panel, report, window, cx| {
            panel.removed(removal, items, report, window, cx)
        });
    }

    pub(super) fn switch_to(
        &mut self,
        instance: &ContentInstance,
        entry: ContentSelection,
        version: VersionRef,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.instance.as_ref() != Some(instance) || self.mutation_disabled() {
            self.explain_block(window, cx);
            return;
        }
        let Some((service, _)) = self.selection() else {
            return;
        };
        let work = service.switch(instance, entry, version);
        self.watch_operation(work, window, cx, Self::switched);
    }

    pub(super) fn explain_block(&self, window: &mut Window, cx: &mut App) {
        let key = if self.files_busy {
            "content-index.files-busy"
        } else {
            "content-index.busy"
        };
        notify_error(tr(cx, key), window, cx);
    }

    pub(super) fn watch_operation<R: 'static>(
        &mut self,
        operation: Result<ContentOperation<R>, OperationError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        report: impl FnOnce(&mut Self, R, &mut Window, &mut Context<'_, Self>) + 'static,
    ) {
        let operation = match operation {
            Ok(operation) => operation,
            Err(error) => return operation_error(error, window, cx),
        };
        let instance = self.instance.clone();
        self.working = true;
        cx.notify();
        cx.spawn_in(window, async move |panel, cx| {
            let result = operation.result().await;
            Self::finish_operation(panel, cx, instance, result, report);
        })
        .detach();
    }

    fn removed(
        &mut self,
        removal: ContentRemoval,
        original: Vec<ContentSelection>,
        report: RemovalReport,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let succeeded = report
            .items
            .iter()
            .filter(|item| matches!(item.outcome, RemovalOutcome::Removed(_)))
            .count();
        let unsupported: BTreeSet<_> = report
            .items
            .iter()
            .filter(|item| item.outcome == RemovalOutcome::RecycleUnsupported)
            .map(|item| item.relative_path.as_str())
            .collect();
        let failed = report.items.len() - succeeded - unsupported.len();
        Self::report_counts(
            "content-index.removal-result",
            succeeded,
            failed,
            window,
            cx,
        );
        if removal == ContentRemoval::Recycle && !unsupported.is_empty() {
            let files = original
                .into_iter()
                .filter(|item| unsupported.contains(item.relative_path.as_str()))
                .collect();
            self.confirm(
                Command::Remove(ContentRemoval::Permanent, files),
                None,
                window,
                cx,
            );
        }
    }

    fn upgraded(&mut self, report: UpgradeReport, window: &mut Window, cx: &mut Context<'_, Self>) {
        let succeeded = report
            .items
            .iter()
            .filter(|item| matches!(item.outcome, SwitchOutcome::Replaced(_)))
            .count();
        Self::report_counts(
            "content-index.upgrade-result",
            succeeded,
            report.items.len() - succeeded,
            window,
            cx,
        );
        report_required(&report.missing_required, window, cx);
        for item in report.items {
            report_backup(&item.outcome, window, cx);
        }
    }

    fn switched(&mut self, report: SwitchReport, window: &mut Window, cx: &mut Context<'_, Self>) {
        match report.outcome {
            SwitchOutcome::Replaced(_) => {
                cx.emit(ContentFeedback(
                    tr(cx, "content-index.switch-result").into(),
                ));
                report_required(&report.missing_required, window, cx);
                report_backup(&report.outcome, window, cx);
            }
            outcome => notify_error(switch_error(&outcome, cx), window, cx),
        }
    }

    pub(super) fn reveal_selection(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let mut selected = self.selected.items(&self.entries);
        let Some(entry) = selected.next() else { return };
        let target = if selected.next().is_some() {
            None
        } else {
            Some(entry.relative_path.clone())
        };
        self.reveal(target, window, cx);
    }

    pub(super) fn reveal(
        &self,
        entry: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((service, instance)) = self.selection() else {
            return;
        };
        let (service, instance) = (service.clone(), instance.clone());
        let work = cx.background_spawn(async move {
            match entry {
                Some(path) => service.entry_path(&instance, &path),
                None => service.mods_path(&instance),
            }
        });
        cx.spawn_in(window, async move |_, cx| finish_reveal(work.await, cx))
            .detach();
    }
}

impl Command {
    fn labels(&self) -> (&'static str, &'static str, &'static str, usize) {
        match self {
            Self::Remove(ContentRemoval::Recycle, items) => (
                "content-index.delete-title",
                "content-index.delete",
                "content-index.delete-description",
                items.len(),
            ),
            Self::Remove(ContentRemoval::Permanent, items) => (
                "content-index.permanent-title",
                "content-index.permanent-delete",
                "content-index.permanent-description",
                items.len(),
            ),
            Self::Upgrade(items) => (
                "content-index.upgrade-title",
                "content-index.upgrade",
                "content-index.upgrade-description",
                items.len(),
            ),
        }
    }
}

impl ContentIndexDebug {
    fn confirm_button(
        label: &'static str,
        command: &Command,
        instance: &ContentInstance,
        panel: &WeakEntity<Self>,
    ) -> Button {
        let button = Button::new("content-index-confirm-action").label(label);
        let button = match command {
            Command::Remove(..) => button.danger(),
            Command::Upgrade(..) => button.primary(),
        };
        let (command, instance, panel) = (command.clone(), instance.clone(), panel.clone());
        button.on_click(move |_, window, cx| {
            window.close_dialog(cx);
            let command = command.clone();
            let _ = panel.update(cx, |p, cx| p.execute(&instance, command, window, cx));
        })
    }

    fn finish_operation<R>(
        panel: WeakEntity<Self>,
        cx: &mut AsyncWindowContext,
        instance: Option<ContentInstance>,
        result: Result<ContentOutput<R>, OperationError>,
        report: impl FnOnce(&mut Self, R, &mut Window, &mut Context<'_, Self>),
    ) {
        let _ = cx.update(|window, cx| {
            let settled = (instance, result);
            let _ = panel.update(cx, |p, cx| p.apply_operation(settled, report, window, cx));
        });
    }

    fn report_counts(
        key: &'static str,
        succeeded: usize,
        failed: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let message = interpolate(
            tr(cx, key),
            &[
                ("succeeded", &succeeded.to_string()),
                ("failed", &failed.to_string()),
            ],
        );
        if succeeded > 0 {
            cx.emit(ContentFeedback(message.clone()));
        }
        if failed > 0 {
            notify_error(message, window, cx);
        } else if succeeded > 0 {
            window.push_notification(Notification::success(message), cx);
        }
    }

    fn apply_operation<R>(
        &mut self,
        settled: (
            Option<ContentInstance>,
            Result<ContentOutput<R>, OperationError>,
        ),
        report: impl FnOnce(&mut Self, R, &mut Window, &mut Context<'_, Self>),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (instance, result) = settled;
        self.working = false;
        cx.notify();
        if self.instance != instance {
            return;
        }
        self.terminal = None;
        match result {
            Ok(output) => {
                self.reload(output.revision, cx);
                report(self, output.report, window, cx);
            }
            Err(error) => {
                self.reload(0, cx);
                operation_error(error, window, cx);
            }
        }
    }
}
