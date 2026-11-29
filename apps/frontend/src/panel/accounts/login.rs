// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Runs sign-in attempts off the GPUI thread and routes browser actions to it.

use std::sync::Arc;

use axlauncher_core::desktop::accounts::{AccountId, Action, LauncherId, Reply, SignInCommit};
use axlauncher_ui::{AsyncApp, Context, WeakEntity};
use tokio::sync::mpsc;

use super::{
    AccountSnapshot, AccountSnapshotSlot, AccountsPanel, DesktopAccounts, SignInCancellation,
    view_state::AccountTask,
};

type LoginResult = Result<Option<AccountSnapshot>, String>;

pub(super) use axlauncher_core::desktop::accounts::Method;

pub(super) struct Attempt {
    pub(super) stage: Stage,
    pub(super) cancellation: SignInCancellation,
}

pub(super) enum Stage {
    Starting,
    Browser { url: String },
    Device { url: String, code: String },
}

impl AccountsPanel {
    pub(super) fn sign_in(
        &mut self,
        launcher: LauncherId,
        method: Method,
        expected: Option<AccountId>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(service) = self.service.clone() else {
            return;
        };
        if self.is_busy() {
            return;
        }
        let cancellation = SignInCancellation::default();
        let commit = cancellation.0.clone();
        let (sender, events) = mpsc::unbounded_channel();
        let worker = Arc::clone(&service);
        let request = Action::Microsoft {
            launcher,
            method,
            expected,
            proxy: self.proxy.clone(),
        };
        let cancel = commit.clone();
        let Some(task) = self.run_account_task(
            async move { run(&worker, request, &sender, &commit).await },
            cx,
        ) else {
            return;
        };
        self.observe_sign_in_commit(cancel, cx);
        self.login = Some(Attempt {
            stage: Stage::Starting,
            cancellation,
        });
        self.error = None;
        cx.spawn(async move |view, cx| {
            Self::show_attempt(view, cx, service, events, task).await;
        })
        .detach();
        cx.notify();
    }

    fn show_sign_in(
        &mut self,
        service: &Arc<DesktopAccounts>,
        stage: Stage,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.is_current(service) {
            return;
        }
        let Some(attempt) = &mut self.login else {
            return;
        };
        if attempt.cancellation.0.is_pending()
            && let Stage::Browser { url } = &stage
        {
            cx.open_url(url);
        }
        attempt.stage = stage;
        cx.notify();
    }

    fn finish_sign_in(
        &mut self,
        service: &Arc<DesktopAccounts>,
        result: LoginResult,
        slot: AccountSnapshotSlot,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.is_current(service) {
            return;
        }
        self.login = None;
        match result {
            Ok(snapshot) => self.finish_account_change(snapshot, None, slot, cx),
            Err(error) => self.finish_account_change(None, Some(error), slot, cx),
        }
    }

    pub(super) fn cancel_sign_in(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(attempt) = &self.login {
            attempt.cancellation.0.cancel();
        }
        cx.notify();
    }
    async fn show_attempt(
        view: WeakEntity<Self>,
        cx: &mut AsyncApp,
        service: Arc<DesktopAccounts>,
        mut events: mpsc::UnboundedReceiver<Stage>,
        task: AccountTask<LoginResult>,
    ) {
        while let Some(stage) = events.recv().await {
            let _ = view.update(cx, |view, cx| view.show_sign_in(&service, stage, cx));
        }
        let (result, slot) = task.await;
        let _ = view.update(cx, |view, cx| {
            view.finish_sign_in(&service, result, slot, cx)
        });
    }
}

async fn run(
    service: &DesktopAccounts,
    request: Action,
    sender: &mpsc::UnboundedSender<Stage>,
    commit: &SignInCommit,
) -> LoginResult {
    match service
        .sign_in(request, commit, |reply| match reply {
            Reply::Saving => commit.confirm_commit(),
            Reply::Browser { url } => {
                let _ = sender.send(Stage::Browser { url });
            }
            Reply::Device { url, code } => {
                let _ = sender.send(Stage::Device { url, code });
            }
            _ => (),
        })
        .await
        .map_err(|error| error.to_string())?
    {
        Some(Reply::Snapshot { snapshot, .. }) => Ok(Some(snapshot)),
        None => Ok(None),
        _ => Err("The account worker sent an invalid sign-in result.".into()),
    }
}
