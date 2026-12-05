// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeSet, HashSet};

use axlauncher_core::desktop::{
    content::{ContentError, ContentInstance, DesktopContent, ProjectRef, ResourceKind},
    content_catalog::{ProjectKind, SearchTarget},
    instance_model::InstanceKey,
};
use axlauncher_scheduler::UiKey;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Button, Context, IntoElement, Label, RadioGroup, Sizable, Window, h_flex,
};

use crate::{
    content_cart::CartKey,
    i18n::{interpolate, tr},
    ui_scheduler::submit_latest_window_reply,
};

use super::{Discover, Mode};

#[path = "instance/cart.rs"]
mod cart;

const INVENTORY: UiKey = "discover.instance-inventory";
const TARGETS: UiKey = "discover.instance-targets";

pub(crate) enum DiscoverContext {
    Catalog,
    Instance(Box<InstanceSearch>),
}

pub(crate) struct InstanceSearch {
    key: InstanceKey,
    instance: ContentInstance,
    name: String,
    targets: Vec<(ResourceKind, SearchTarget)>,
    selected: usize,
    service: DesktopContent,
    installed: BTreeSet<ProjectRef>,
    filter_by_instance: bool,
}

impl InstanceSearch {
    pub(crate) fn new(
        instance: ContentInstance,
        name: String,
        service: DesktopContent,
    ) -> Option<Self> {
        let key = instance.key()?;
        Some(Self {
            key,
            instance,
            name,
            targets: Vec::new(),
            selected: 0,
            service,
            installed: BTreeSet::new(),
            filter_by_instance: true,
        })
    }

    fn selected(&self) -> Option<&(ResourceKind, SearchTarget)> {
        self.targets.get(self.selected)
    }

    fn cart_key(&self) -> Option<CartKey> {
        Some((self.key.clone(), self.selected()?.0))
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
        self.load_instance_targets(window, cx);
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

    pub(super) fn target(&self) -> Option<&(ResourceKind, SearchTarget)> {
        self.instance_search()?.selected()
    }

    pub(super) fn search_target(&self) -> Option<&(ResourceKind, SearchTarget)> {
        self.instance_search()
            .filter(|source| source.filter_by_instance)?
            .selected()
    }

    fn toggle_instance_filters(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let DiscoverContext::Instance(source) = &mut self.context else {
            return;
        };
        source.filter_by_instance = !source.filter_by_instance;
        self.clear_results(cx);
        self.submit(window, cx);
    }

    pub(super) fn render_instance_filters(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let source = self.instance_search()?;
        let (kind, target) = source.selected()?;
        let kind = ProjectKind::for_resource(*kind)?;
        let (summary, action) = if source.filter_by_instance {
            let separator = tr(cx, "discover.list-separator");
            let loaders = target
                .loaders()
                .iter()
                .map(|loader| loader_label(loader))
                .collect::<Vec<_>>()
                .join(separator);
            let summary = format!(
                "{} · Minecraft {} · {loaders}",
                super::kind_picker::kind_label(kind, cx),
                target.minecraft()
            );
            let text = interpolate(
                tr(cx, "discover.active-instance-filters"),
                &[("filters", &summary)],
            );
            (text, "discover.clear-instance-filters")
        } else {
            (
                tr(cx, "discover.no-instance-filters").to_owned(),
                "discover.restore-instance-filters",
            )
        };
        Some(
            h_flex()
                .items_center()
                .gap_2()
                .child(Label::new(summary).text_sm())
                .child(
                    Button::new("discover-instance-target-filters")
                        .small()
                        .label(tr(cx, action))
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.toggle_instance_filters(window, cx)
                        })),
                )
                .into_any_element(),
        )
    }

    fn load_instance_targets(&self, window: &Window, cx: &mut Context<'_, Self>) {
        let Some(source) = self.instance_search() else {
            return;
        };
        let (service, instance) = (source.service.clone(), source.instance.clone());
        submit_latest_window_reply(
            &self.inventory_scheduler,
            TARGETS,
            async move { service.browse_targets(&instance).await },
            |view, result, window, cx| view.apply_targets(result, window, cx),
            window,
            cx,
        );
    }

    fn apply_targets(
        &mut self,
        result: Result<Vec<(ResourceKind, SearchTarget)>, ContentError>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let DiscoverContext::Instance(source) = &mut self.context else {
            return;
        };
        match result {
            Ok(targets) if !targets.is_empty() => {
                source.targets = targets;
                self.submit(window, cx);
            }
            Ok(_) => self.error = Some(tr(cx, "content-cart.target-unavailable").into()),
            Err(error) => {
                tracing::debug!(%error, "could not read catalog targets for Discover");
                self.error = Some(tr(cx, "content-cart.target-unavailable").into());
            }
        }
    }

    pub(super) fn render_destinations(&self, cx: &Context<'_, Self>) -> Option<RadioGroup> {
        let source = self.instance_search()?;
        source.selected()?;
        Some(
            RadioGroup::horizontal("instance-content-kind")
                .children(source.targets.iter().filter_map(|(kind, _)| {
                    Some(super::kind_picker::kind_label(
                        ProjectKind::for_resource(*kind)?,
                        cx,
                    ))
                }))
                .selected_index(source.filter_by_instance.then_some(source.selected))
                .on_change(cx.listener(Self::choose_destination)),
        )
    }

    fn choose_destination(
        &mut self,
        index: &usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let DiscoverContext::Instance(source) = &mut self.context else {
            return;
        };
        if *index >= source.targets.len()
            || (*index == source.selected && source.filter_by_instance)
        {
            return;
        }
        source.selected = *index;
        source.filter_by_instance = true;
        self.mode = Mode::Search;
        self.clear_results(cx);
        self.submit(window, cx);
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
            async move { service.installed_projects(&instance).await },
            move |view, result, _, _| view.apply_inventory(&key, result),
            window,
            cx,
        );
    }

    fn apply_inventory(
        &mut self,
        key: &InstanceKey,
        result: Result<BTreeSet<ProjectRef>, ContentError>,
    ) {
        let DiscoverContext::Instance(source) = &mut self.context else {
            return;
        };
        if &source.key != key {
            return;
        }
        match result {
            Ok(installed) => source.installed = installed,
            Err(error) => tracing::debug!(%error, "could not read installed content for Discover"),
        }
    }
}

fn loader_label(loader: &str) -> &str {
    match loader {
        "fabric" => "Fabric",
        "legacy-fabric" => "Legacy Fabric",
        "forge" => "Forge",
        "neoforge" => "NeoForge",
        "quilt" => "Quilt",
        "iris" => "Iris",
        "optifine" => "OptiFine",
        _ => loader,
    }
}
