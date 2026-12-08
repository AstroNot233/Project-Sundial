// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::rc::Rc;

use axlauncher_core::desktop::content::{
    CandidateScope, ContentError, ContentInstance, ContentSelection, DesktopContent, Platform,
    VersionCandidate, VersionCursor, VersionPage, VersionQuery, VersionRef,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, App, Button, Checkbox, Context, Disableable, ElementId, Entity, InputEvent,
    InputState, IntoElement, Label, Render, Sizable, Task, WeakEntity, Window, WindowExt, h_flex,
    open_quiet_dialog, text_input, v_flex,
};

use crate::i18n::{interpolate, tr};

use super::ContentIndexDebug;
use super::feedback::warning_text;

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
        if entry.is_pack_locked() {
            show_locked_versions(name, window, cx);
            return;
        }
        let (service, instance) = (service.clone(), instance.clone());
        let selection = ContentSelection::from(entry);
        let choose = Self::choose_version(cx.weak_entity(), instance.clone(), selection.clone());
        let curseforge =
            details.project.and_then(|project| project.platform()) == Some(Platform::CurseForge);
        let source = Source {
            service,
            instance,
            selection,
        };
        let dialog = cx.new(|cx| Versions::new(source, choose, curseforge, window, cx));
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

fn show_locked_versions(name: String, window: &mut Window, cx: &mut App) {
    open_quiet_dialog(window, cx, move |surface, _, cx| {
        let title = interpolate(
            tr(cx, "content-index.versions-title"),
            &[("project", &name)],
        );
        surface
            .title(title)
            .child(Label::new(tr(cx, "content-index.pack-locked")))
    });
}

#[derive(Clone)]
struct Source {
    service: DesktopContent,
    instance: ContentInstance,
    selection: ContentSelection,
}

struct Versions {
    source: Source,
    choose: Rc<Choose>,
    state: State,
    all: bool,
    filter: Option<Entity<InputState>>,
    minecraft: Option<String>,
    next: Option<VersionCursor>,
    page_failed: bool,
    generation: u64,
    task: Option<Task<()>>,
}

enum State {
    Loading,
    Loaded(Vec<VersionCandidate>),
    Failed,
}

impl Versions {
    fn new(
        source: Source,
        choose: Rc<Choose>,
        curseforge: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let filter = curseforge.then(|| cx.new(|cx| InputState::new(window, cx)));
        if let Some(input) = &filter {
            cx.subscribe(input, Self::filter_event).detach();
        }
        let mut this = Self {
            source,
            choose,
            state: State::Loading,
            all: false,
            filter,
            minecraft: None,
            next: None,
            page_failed: false,
            generation: 0,
            task: None,
        };
        this.load(false, cx);
        this
    }

    fn load(&mut self, all: bool, cx: &mut Context<'_, Self>) {
        self.all = all;
        self.minecraft = self.filter.as_ref().filter(|_| all).and_then(|input| {
            let value = input.read(cx).value();
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_owned())
        });
        self.next = None;
        self.state = State::Loading;
        self.request(None, cx);
    }

    fn filter_event(
        &mut self,
        _: Entity<InputState>,
        event: &InputEvent,
        cx: &mut Context<'_, Self>,
    ) {
        if self.all
            && matches!(
                event,
                InputEvent::PressEnter {
                    secondary: false,
                    shift: false
                }
            )
        {
            self.load(true, cx);
        }
    }

    fn more(&mut self, cx: &mut Context<'_, Self>) {
        if self.task.is_none()
            && let Some(next) = self.next.clone()
        {
            self.request(Some(next), cx);
        }
    }

    fn request(&mut self, next: Option<VersionCursor>, cx: &mut Context<'_, Self>) {
        self.page_failed = false;
        self.generation += 1;
        let generation = self.generation;
        let append = next.is_some();
        let source = self.source.clone();
        let scope = if self.all {
            CandidateScope::All
        } else {
            CandidateScope::Compatible
        };
        let query = VersionQuery {
            scope,
            minecraft: self.minecraft.clone(),
            next,
        };
        self.task = Some(cx.spawn(async move |dialog, cx| {
            let result = source
                .service
                .versions(&source.instance, &source.selection, query)
                .await;
            let completed = (generation, append, result);
            let _ = dialog.update(cx, |dialog, cx| dialog.loaded(completed, cx));
        }));
        cx.notify();
    }

    fn loaded(
        &mut self,
        completed: (u64, bool, Result<VersionPage, ContentError>),
        cx: &mut Context<'_, Self>,
    ) {
        let (generation, append, result) = completed;
        if self.generation != generation {
            return;
        }
        self.task = None;
        match result {
            Ok(page) => self.apply_page(page, append),
            Err(_) if append => self.page_failed = true,
            Err(_) => self.state = State::Failed,
        }
        cx.notify();
    }

    fn apply_page(&mut self, page: VersionPage, append: bool) {
        self.next = page.next;
        let State::Loaded(items) = &mut self.state else {
            self.state = State::Loaded(page.items);
            return;
        };
        if append {
            append_versions(items, page.items);
        }
    }

    fn body(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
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
            .children(
                self.page_failed
                    .then(|| Label::new(tr(cx, "content-index.versions-page-failed"))),
            )
            .children(self.next.as_ref().map(|_| more_button(self, cx)))
    }

    fn filter_control(&self, cx: &mut Context<'_, Self>) -> Option<impl IntoElement + use<>> {
        let input = self.filter.as_ref().filter(|_| self.all)?;
        let label = tr(cx, "content-index.versions-game-version");
        Some(
            h_flex()
                .gap_2()
                .child(Label::new(label))
                .child(text_input(input, false, cx).aria_label(label))
                .child(
                    Button::new("content-index-filter-versions")
                        .label(tr(cx, "content-index.versions-filter"))
                        .outline()
                        .small()
                        .on_click(cx.listener(|dialog, _, _, cx| dialog.load(true, cx))),
                ),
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
            .children(self.filter_control(cx))
            .child(self.body(cx))
    }
}

fn append_versions(items: &mut Vec<VersionCandidate>, page: Vec<VersionCandidate>) {
    let mut seen: std::collections::BTreeSet<_> = items
        .iter()
        .map(|item| item.version.reference.clone())
        .collect();
    items.extend(
        page.into_iter()
            .filter(|item| seen.insert(item.version.reference.clone())),
    );
    items.sort_by_key(|item| std::cmp::Reverse(item.version.published_at));
}

fn more_button(dialog: &Versions, cx: &mut Context<'_, Versions>) -> Button {
    let loading = dialog.task.is_some();
    let label = if loading {
        "content-index.versions-loading"
    } else if dialog.page_failed {
        "content-index.versions-retry"
    } else {
        "content-index.versions-more"
    };
    Button::new("content-index-more-versions")
        .label(tr(cx, label))
        .outline()
        .small()
        .disabled(loading)
        .on_click(cx.listener(|dialog, _, _, cx| dialog.more(cx)))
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
#[path = "../../../../../../tests/frontend/app/src/panel/instances/content_index/versions.rs"]
mod tests;
