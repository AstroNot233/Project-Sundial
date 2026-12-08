// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::content::ContentPlan;
use axlauncher_ui::{AsyncApp, Context, WeakEntity};

use crate::content_cart::{Analysis, AnalysisReply, CartKey, destination};

use super::Discover;

impl Discover {
    pub(super) fn prefetch_plan(&mut self, key: &CartKey, cx: &mut Context<'_, Self>) {
        let Some(source) = self.instance_search().filter(|source| source.key == key.0) else {
            return;
        };
        let roots = self.cart.selected(key).cloned().collect::<Vec<_>>();
        if roots.is_empty() {
            return;
        }
        let (service, instance) = (source.service.clone(), source.instance.clone());
        let analysis = match destination(key.1, None) {
            Some(destination) => Analysis::plan(async move {
                service
                    .plan(&instance, destination, roots, Vec::new())
                    .await
            }),
            None => Analysis::worlds(async move { service.data_pack_worlds(&instance).await }),
        };
        self.watch_plan(key, &analysis, cx);
        self.cart.prefetch(key, analysis, cx);
    }

    /// Shows the resolved plan in the install list once its analysis finishes.
    fn watch_plan(&self, key: &CartKey, analysis: &Analysis, cx: &mut Context<'_, Self>) {
        let Analysis::Plan(reply) = analysis.clone() else {
            return;
        };
        let (key, revision) = (key.clone(), self.cart.revision(key));
        cx.spawn(async move |view, cx| Self::resolve_plan(view, cx, reply, key, revision).await)
            .detach();
    }

    async fn resolve_plan(
        view: WeakEntity<Self>,
        cx: &mut AsyncApp,
        reply: AnalysisReply<ContentPlan>,
        key: CartKey,
        revision: u64,
    ) {
        let Ok(plan) = reply.await else { return };
        let resolved = view.update(cx, |view, cx| {
            view.cart.resolve(&key, revision, plan);
            cx.notify();
        });
        if let Err(error) = resolved {
            tracing::debug!(%error, "Discover closed before the install plan resolved");
        }
    }
}
