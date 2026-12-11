// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::rc::Rc;

use axlauncher_core::desktop::{
    content::{ContentInstallReport, OperationError, ProjectRef, ResourceKind},
    content_catalog::{ProjectKind, ProjectSummary},
};
use axlauncher_ui::{
    AnyElement, App, Context, Disableable, ElementId, IntoElement, WeakEntity, Window, add_button,
};

use crate::{
    content_cart::{
        CartEntry, CartKey,
        review::{self, ReviewRequest},
    },
    i18n::tr,
    ui_scheduler::ui_scheduler,
};

use super::super::project_labels::primary_name;
use super::{Discover, InstallationCheck};

impl Discover {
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
        let refs = Self::project_refs(project)?;
        let reference = refs.first()?;
        let id = ElementId::Name(format!("content-cart-toggle-{}", reference.as_str()).into());
        if key.1 != ResourceKind::DataPack
            && let Some(status) = self.installed_action(&source.installed, &refs, &id, cx)
        {
            return Some(status);
        }
        let pending = self.cart.contains_any(&key, &refs);
        let label = if pending {
            "content-cart.in-list"
        } else {
            "content-cart.add-to-list"
        };
        let entry = CartEntry::new(
            primary_name(project, cx).to_owned(),
            project.icon_url.clone(),
        );
        Some(
            add_button(id, false, pending, cx)
                .label(tr(cx, label))
                .on_click(cx.listener(move |view, _, _, cx| {
                    // The row behind the action opens the project on click.
                    cx.stop_propagation();
                    view.toggle_pending(&refs, entry.clone(), cx)
                }))
                .into_any_element(),
        )
    }

    fn installed_action(
        &self,
        installed: &InstallationCheck,
        refs: &[ProjectRef],
        id: &ElementId,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let button = match installed {
            InstallationCheck::Ready(installed)
                if refs.iter().any(|project| installed.contains(project)) =>
            {
                add_button(id.clone(), false, true, cx).label(tr(cx, "content-cart.installed"))
            }
            InstallationCheck::Ready(installed)
                if refs
                    .first()
                    .is_some_and(|project| installed.is_addable(project)) =>
            {
                return None;
            }
            InstallationCheck::Checking => add_button(id.clone(), false, false, cx)
                .label(tr(cx, "content-cart.checking-installed"))
                .disabled(true),
            InstallationCheck::Ready(_) | InstallationCheck::Unavailable => {
                add_button(id.clone(), false, false, cx)
                    .label(tr(cx, "content-cart.retry-installed"))
                    .on_click(cx.listener(Self::retry_installation_check))
            }
        };
        Some(button.into_any_element())
    }

    fn retry_installation_check(
        &mut self,
        _: &axlauncher_ui::ClickEvent,
        _: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        self.invalidate_inventory(cx);
    }

    fn project_refs(project: &ProjectSummary) -> Option<Vec<ProjectRef>> {
        let parse = |source: super::super::Provider, id: &str| {
            ProjectRef::parse(&format!("{}:{id}", source.platform()?))
        };
        let main = parse(project.source, &project.id)?;
        let other = project
            .counterpart
            .as_ref()
            .and_then(|(source, id)| parse(*source, id));
        Some(std::iter::once(main).chain(other).collect())
    }

    fn toggle_pending(
        &mut self,
        refs: &[ProjectRef],
        entry: CartEntry,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(source) = self.instance_search() else {
            return;
        };
        let Some(key) = source.cart_key() else {
            return;
        };
        if key.1 != ResourceKind::DataPack
            && !matches!(&source.installed, InstallationCheck::Ready(installed)
                if refs.first().is_some_and(|project| installed.is_addable(project))
                    && !refs.iter().any(|project| installed.contains(project)))
        {
            return;
        }
        self.cart.toggle_identity(key.clone(), refs, entry);
        self.prefetch_plan(&key, cx);
        cx.notify();
    }

    /// Applies a change to the current list, then plans the new selection.
    pub(in crate::discover) fn change_cart(
        &mut self,
        cx: &mut Context<'_, Self>,
        change: impl FnOnce(&mut crate::content_cart::ContentCart, &CartKey),
    ) {
        let Some(key) = self.cart_key() else {
            return;
        };
        change(&mut self.cart, &key);
        self.prefetch_plan(&key, cx);
        cx.notify();
    }

    pub(in crate::discover) fn review_pending(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.cart_inventory_checking() {
            return;
        }
        let Some(source) = self.instance_search() else {
            return;
        };
        let Some(key) = source.cart_key() else { return };
        let roots: Vec<_> = self
            .cart
            .selected(&key)
            .filter(|project| !self.is_installed_in_cart_target(project))
            .cloned()
            .collect();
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
            Ok(_) => view.settle_pending(key, projects, cx),
            Err(_) => {
                view.cart.invalidate_analysis(key);
                view.prefetch_plan(key, cx);
            }
        }) {
            tracing::debug!(%error, "Discover closed before the install completed");
        }
    }

    fn settle_pending(
        &mut self,
        key: &CartKey,
        projects: &[ProjectRef],
        cx: &mut Context<'_, Self>,
    ) {
        self.cart.settled(key, projects);
        self.prefetch_plan(key, cx);
        if self.cart_key().as_ref() == Some(key) {
            self.load_instance_inventory(cx);
        }
        cx.notify();
    }
}
