// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    collections::{BTreeSet, HashSet},
    rc::Rc,
};

use axlauncher_core::desktop::{
    content::{
        ContentError, ContentInstallReport, ContentInstance, ContentList, DesktopContent, Platform,
        ProjectRef, ResourceKind,
    },
    content_catalog::{ProjectSummary, Provider, SearchTarget},
    instance_model::InstanceKey,
};
use axlauncher_scheduler::UiKey;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, App, Button, Context, Disableable, ElementId, IntoElement, Label, Sizable,
    WeakEntity, Window, h_flex,
};

use crate::{
    content_cart::review::{self, ReviewRequest},
    i18n::{interpolate, tr},
    ui_scheduler::{submit_latest_window_reply, ui_scheduler},
};

use super::{Discover, Mode};

const INVENTORY: UiKey = "discover.instance-inventory";

pub(crate) enum DiscoverContext {
    Catalog,
    Instance(Box<InstanceSearch>),
}

pub(crate) struct InstanceSearch {
    key: InstanceKey,
    instance: ContentInstance,
    name: String,
    target: SearchTarget,
    service: DesktopContent,
    installed: BTreeSet<ProjectRef>,
}

impl InstanceSearch {
    pub(crate) fn new(
        instance: ContentInstance,
        name: String,
        target: SearchTarget,
        service: DesktopContent,
    ) -> Option<Self> {
        let key = instance.key()?;
        Some(Self {
            key,
            instance,
            name,
            target,
            service,
            installed: BTreeSet::new(),
        })
    }
}

impl Discover {
    pub(crate) fn open_instance(
        &mut self,
        source: InstanceSearch,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.clear_results(cx);
        self.mode = Mode::Search;
        self.context = DiscoverContext::Instance(Box::new(source));
        self.load_instance_inventory(window, cx);
        self.submit(window, cx);
    }

    pub(crate) fn open_catalog(&mut self, cx: &mut Context<'_, Self>) {
        if self.instance_search().is_some() {
            self.inventory_scheduler.cancel_pending();
            self.context = DiscoverContext::Catalog;
            self.clear_results(cx);
        }
    }

    pub(crate) fn prune_cart(&mut self, entries: &[ContentInstance], cx: &mut Context<'_, Self>) {
        let live: HashSet<_> = entries.iter().filter_map(ContentInstance::key).collect();
        self.cart.prune(&live);
        if self
            .instance_search()
            .is_some_and(|source| !entries.contains(&source.instance))
        {
            self.open_catalog(cx);
        }
    }

    pub(super) fn instance_search(&self) -> Option<&InstanceSearch> {
        match &self.context {
            DiscoverContext::Instance(source) => Some(source),
            DiscoverContext::Catalog => None,
        }
    }

    pub(super) fn target(&self) -> Option<SearchTarget> {
        self.instance_search().map(|source| source.target.clone())
    }

    fn load_instance_inventory(&self, window: &Window, cx: &mut Context<'_, Self>) {
        let Some(source) = self.instance_search() else {
            return;
        };
        let (service, instance, key) = (
            source.service.clone(),
            source.instance.clone(),
            source.key.clone(),
        );
        submit_latest_window_reply(
            &self.inventory_scheduler,
            INVENTORY,
            async move { service.list(&instance).await },
            move |view, result, _, _| view.apply_inventory(&key, result),
            window,
            cx,
        );
    }

    fn apply_inventory(&mut self, key: &InstanceKey, result: Result<ContentList, ContentError>) {
        let DiscoverContext::Instance(source) = &mut self.context else {
            return;
        };
        if &source.key != key {
            return;
        }
        match result {
            Ok(list) => {
                source.installed = list
                    .entries
                    .iter()
                    .filter(|entry| entry.kind() == ResourceKind::Mod && entry.enabled)
                    .flat_map(|entry| entry.identities().cloned())
                    .collect()
            }
            Err(error) => tracing::debug!(%error, "could not read installed content for Discover"),
        }
    }

    pub(super) fn cart_summary(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let source = self.instance_search()?;
        let count = self.cart.projects(&source.key).count();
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

    pub(super) fn cart_button(
        &self,
        project: &ProjectSummary,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let source = self.instance_search()?;
        if !project.kinds.contains(&super::ProjectKind::Mod) {
            return None;
        }
        let project = self.project_reference(&project.id)?;
        if source.installed.contains(&project) {
            return Some(
                Label::new(tr(cx, "content-cart.satisfied-group"))
                    .text_sm()
                    .into_any_element(),
            );
        }
        let pending = self.cart.contains(&source.key, &project);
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
        let Some(source) = self.instance_search() else {
            return;
        };
        let key = source.key.clone();
        self.cart.toggle(&key, project);
        cx.notify();
    }

    fn review_pending(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(source) = self.instance_search() else {
            return;
        };
        let roots = self.cart.projects(&source.key).cloned().collect::<Vec<_>>();
        if roots.is_empty() {
            return;
        }
        let request = ReviewRequest {
            service: source.service.clone(),
            instance: source.instance.clone(),
            roots: roots.clone(),
        };
        let (entity, key) = (cx.weak_entity(), source.key.clone());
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
        key: &InstanceKey,
        projects: &[ProjectRef],
        report: &ContentInstallReport,
        cx: &mut App,
    ) {
        if let Err(error) = entity.update(cx, |view, cx| {
            view.settle_pending(key, projects, report, cx);
        }) {
            tracing::debug!(%error, "Discover closed before the install completed");
        }
    }

    fn settle_pending(
        &mut self,
        key: &InstanceKey,
        projects: &[ProjectRef],
        report: &ContentInstallReport,
        cx: &mut Context<'_, Self>,
    ) {
        self.cart.settled(key, projects);
        if let DiscoverContext::Instance(source) = &mut self.context
            && &source.key == key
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
