// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::rc::Rc;

use axlauncher_core::desktop::content::{
    CandidateScope, ContentInstance, ContentSelection, DesktopContent, VersionCandidate, VersionRef,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, App, Button, Checkbox, Context, Disableable, ElementId, IntoElement, Label,
    Render, Sizable, Task, WeakEntity, Window, WindowExt, h_flex, v_flex,
};

use crate::i18n::{interpolate, tr};

use super::ContentIndexDebug;
use super::actions::warning_text;

type Choose = dyn Fn(VersionRef, &mut Window, &mut App);

impl ContentIndexDebug {
    pub(super) fn versions(&self, path: &str, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((service, instance)) = self.selection() else {
            return;
        };
        let Some(entry) = self
            .entries
            .iter()
            .find(|entry| entry.relative_path == path)
        else {
            return;
        };
        let details = entry.catalog_details();
        let name = details.project_name.unwrap_or(path).to_owned();
        let modpack = self.modpack;
        let (service, instance) = (service.clone(), instance.clone());
        let selection = ContentSelection::from(entry);
        let choose = Self::choose_version(cx.weak_entity(), instance.clone(), selection);
        let dialog =
            cx.new(|cx| Versions::new(service, instance, path.to_owned(), choose, modpack, cx));
        window.open_dialog(cx, move |surface, _, cx| {
            let title = interpolate(
                tr(cx, "content-index.versions-title"),
                &[("project", &name)],
            );
            surface.title(title).child(dialog.clone())
        });
    }

    fn choose_version(
        panel: WeakEntity<Self>,
        instance: ContentInstance,
        selection: ContentSelection,
    ) -> Rc<Choose> {
        Rc::new(move |version, window, cx| {
            window.close_dialog(cx);
            Self::accept_version(&panel, &instance, selection.clone(), version, window, cx);
        })
    }

    fn accept_version(
        panel: &WeakEntity<Self>,
        instance: &ContentInstance,
        selection: ContentSelection,
        version: VersionRef,
        window: &mut Window,
        cx: &mut App,
    ) {
        let _ = panel.update(cx, |panel, cx| {
            panel.switch_to(instance, selection, version, window, cx)
        });
    }
}

struct Versions {
    service: DesktopContent,
    instance: ContentInstance,
    path: String,
    choose: Rc<Choose>,
    modpack: bool,
    state: State,
    all: bool,
    task: Option<Task<()>>,
}

enum State {
    Loading,
    Loaded(Vec<VersionCandidate>),
    Failed,
}

impl Versions {
    fn new(
        service: DesktopContent,
        instance: ContentInstance,
        path: String,
        choose: Rc<Choose>,
        modpack: bool,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let mut this = Self {
            service,
            instance,
            path,
            choose,
            modpack,
            state: State::Loading,
            all: false,
            task: None,
        };
        this.load(false, cx);
        this
    }

    fn load(&mut self, all: bool, cx: &mut Context<'_, Self>) {
        self.all = all;
        self.state = State::Loading;
        let (service, instance, path) = (
            self.service.clone(),
            self.instance.clone(),
            self.path.clone(),
        );
        let scope = if all {
            CandidateScope::All
        } else {
            CandidateScope::Compatible
        };
        self.task = Some(cx.spawn(async move |dialog, cx| {
            let result = service.versions(&instance, &path, scope).await;
            let _ = dialog.update(cx, |dialog, cx| dialog.loaded(all, result, cx));
        }));
        cx.notify();
    }

    fn loaded(
        &mut self,
        all: bool,
        result: Result<Vec<VersionCandidate>, axlauncher_core::desktop::content::ContentError>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.all == all {
            self.state = result.map_or(State::Failed, State::Loaded);
            cx.notify();
        }
    }

    fn body(&self, cx: &App) -> impl IntoElement + use<> {
        let message = match &self.state {
            State::Loading => Some("content-index.versions-loading"),
            State::Failed => Some("content-index.versions-failed"),
            State::Loaded(values) if values.is_empty() => Some("content-index.versions-empty"),
            State::Loaded(_) => None,
        };
        let rows = match &self.state {
            State::Loaded(values) => values.as_slice(),
            _ => &[],
        };
        v_flex()
            .id("content-index-version-list")
            .gap_2()
            .max_h_64()
            .overflow_y_scroll()
            .children(message.map(|key| Label::new(tr(cx, key)).text_sm()))
            .children(
                rows.iter()
                    .map(|candidate| card(candidate, Rc::clone(&self.choose), cx)),
            )
    }
}

impl Render for Versions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex()
            .gap_3()
            .child(
                Checkbox::new("content-index-incompatible")
                    .label(tr(cx, "content-index.show-incompatible"))
                    .checked(self.all)
                    .on_click(cx.listener(|dialog, checked, _, cx| dialog.load(*checked, cx))),
            )
            .children(self.modpack.then(|| {
                Label::new(tr(cx, "content-index.modpack-warning"))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
            }))
            .child(self.body(cx))
    }
}

fn card(candidate: &VersionCandidate, choose: Rc<Choose>, cx: &App) -> impl IntoElement + use<> {
    version_row(
        &candidate.version.reference,
        &candidate.version.label,
        version_details(candidate, cx),
        candidate.download.is_some() && !candidate.installed,
        choose,
        cx,
    )
}

fn version_details(candidate: &VersionCandidate, cx: &App) -> (Vec<String>, Option<String>) {
    let mut details = Vec::new();
    if candidate.installed {
        details.push(tr(cx, "content-index.installed").to_owned());
    }
    if !candidate.compatible {
        details.push(tr(cx, "content-index.incompatible").into());
    }
    if candidate.download.is_none() {
        details.push(tr(cx, "content-index.manual-only").into());
    }
    let missing = warning_text(
        cx,
        "content-index.missing-required",
        candidate
            .missing_required
            .iter()
            .map(|project| project.as_str()),
    );
    (details, missing)
}

fn version_row(
    reference: &VersionRef,
    name: &str,
    (details, missing): (Vec<String>, Option<String>),
    can_switch: bool,
    choose: Rc<Choose>,
    cx: &App,
) -> impl IntoElement + use<> {
    let reference = reference.clone();
    let row_id = format!("content-index-version:{}", reference.as_str());
    let switch = Button::new(ElementId::Name(
        format!("choose-version:{}", reference.as_str()).into(),
    ))
    .label(tr(cx, "content-index.switch"))
    .small()
    .outline()
    .disabled(!can_switch)
    .on_click(move |_, window, cx| choose(reference.clone(), window, cx));
    v_flex()
        .debug_selector(|| row_id.clone())
        .id(ElementId::Name(row_id.into()))
        .gap_1()
        .border_b_1()
        .border_color(cx.theme().border)
        .py_2()
        .child(
            h_flex()
                .gap_2()
                .justify_between()
                .child(Label::new(name.to_owned()).text_sm())
                .child(switch),
        )
        .children((!details.is_empty()).then(|| {
            Label::new(details.join(tr(cx, "discover.list-separator")))
                .text_xs()
                .text_color(cx.theme().muted_foreground)
        }))
        .children(missing.map(|text| Label::new(text).text_xs().text_color(cx.theme().warning)))
}

#[cfg(test)]
#[path = "../../../../../../tests/apps/frontend/src/panel/instances/content_index/versions.rs"]
mod tests;
