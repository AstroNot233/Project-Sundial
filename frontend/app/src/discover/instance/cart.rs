// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::rc::Rc;

use axlauncher_core::desktop::{
    content::{ContentInstallReport, OperationError, Platform, ProjectRef, ResourceKind},
    content_catalog::{ProjectKind, ProjectSummary, Provider},
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, App, Button, Context, Disableable, ElementId, IntoElement, Label, Sizable,
    WeakEntity, Window, h_flex,
};

use crate::{
    content_cart::{
        Analysis, CartKey, destination,
        review::{self, ReviewRequest},
    },
    i18n::{interpolate, tr},
    ui_scheduler::ui_scheduler,
};

use super::{Discover, DiscoverContext, InstanceSearch};

impl Discover {
    pub(in crate::discover) fn cart_summary(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let source = self.instance_search()?;
        let count = source
            .cart_key()
            .map_or(0, |key| self.cart.projects(&key).count());
        let name = interpolate(
            tr(cx, "content-cart.discover-instance"),
            &[("name", &source.name)],
        );
        let button = interpolate(
            tr(cx, "content-cart.review-count"),
            &[("count", &count.to_string())],
        );
        Some(
            h_flex()
                .justify_between()
                .gap_3()
                .child(Label::new(name))
                .child(
                    Button::new("content-cart-review-pending")
                        .label(button)
                        .small()
                        .disabled(count == 0)
                        .on_click(
                            cx.listener(|view, _, window, cx| view.review_pending(window, cx)),
                        ),
                )
                .into_any_element(),
        )
    }

    pub(in crate::discover) fn cart_button(
        &self,
        project: &ProjectSummary,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let source = self.instance_search()?;
        let key = source.cart_key()?;
        if !source.filter_by_instance {
            return None;
        }
        if !project.kinds.contains(&ProjectKind::for_resource(key.1)?) {
            return None;
        }
        let project = self.project_reference(&project.id)?;
        if key.1 != ResourceKind::DataPack && source.installed.contains(&project) {
            return Some(
                Label::new(tr(cx, "content-cart.satisfied-group"))
                    .text_sm()
                    .into_any_element(),
            );
        }
        let pending = self.cart.contains(&key, &project);
        let label = if pending {
            "content-cart.in-list"
        } else {
            "content-cart.add-to-list"
        };
        Some(
            Button::new(ElementId::Name(
                format!(
                    "content-cart-toggle-{project_id}",
                    project_id = project.as_str()
                )
                .into(),
            ))
            .label(tr(cx, label))
            .small()
            .outline()
            .on_click(cx.listener(move |view, _, _, cx| view.toggle_pending(project.clone(), cx)))
            .into_any_element(),
        )
    }

    fn project_reference(&self, id: &str) -> Option<ProjectRef> {
        let platform = match self.provider {
            Provider::Modrinth => Platform::Modrinth,
            Provider::CurseForge => Platform::CurseForge,
        };
        ProjectRef::parse(&format!("{platform}:{id}"))
    }

    fn toggle_pending(&mut self, project: ProjectRef, cx: &mut Context<'_, Self>) {
        let Some(key) = self.instance_search().and_then(InstanceSearch::cart_key) else {
            return;
        };
        self.cart.toggle(key.clone(), project);
        self.prefetch_plan(&key, cx);
        cx.notify();
    }

    fn prefetch_plan(&mut self, key: &CartKey, cx: &App) {
        let Some(source) = self.instance_search().filter(|source| source.key == key.0) else {
            return;
        };
        let roots = self.cart.projects(key).cloned().collect::<Vec<_>>();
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
        self.cart.prefetch(key, analysis, cx);
    }

    fn review_pending(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(source) = self.instance_search() else {
            return;
        };
        let Some(key) = source.cart_key() else { return };
        let roots = self.cart.projects(&key).cloned().collect::<Vec<_>>();
        if roots.is_empty() {
            return;
        }
        let request = ReviewRequest {
            service: source.service.clone(),
            instance: source.instance.clone(),
            kind: key.1,
            roots: roots.clone(),
            analysis: self.cart.analysis(&key).cloned(),
        };
        let entity = cx.weak_entity();
        review::open(
            request,
            &source.name,
            ui_scheduler(cx),
            Rc::new(move |report, cx| Self::finish_pending(&entity, &key, &roots, report, cx)),
            window,
            cx,
        );
    }

    fn finish_pending(
        entity: &WeakEntity<Self>,
        key: &CartKey,
        projects: &[ProjectRef],
        result: Result<&ContentInstallReport, OperationError>,
        cx: &mut App,
    ) {
        if let Err(error) = entity.update(cx, |view, cx| match result {
            Ok(report) => view.settle_pending(key, projects, report, cx),
            Err(_) => view.cart.invalidate_analysis(key),
        }) {
            tracing::debug!(%error, "Discover closed before the install completed");
        }
    }

    fn settle_pending(
        &mut self,
        key: &CartKey,
        projects: &[ProjectRef],
        report: &ContentInstallReport,
        cx: &mut Context<'_, Self>,
    ) {
        self.cart.settled(key, projects);
        self.prefetch_plan(key, cx);
        if let DiscoverContext::Instance(source) = &mut self.context
            && source.key == key.0
        {
            let installed = projects
                .iter()
                .chain(&report.installed)
                .chain(&report.enabled)
                .chain(&report.satisfied);
            source.installed.extend(installed.cloned());
        }
        cx.notify();
    }
}
