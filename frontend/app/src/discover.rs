// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Request and result state for the Discover page.

use axlauncher_content_render::{ContentDocument, ContentImages, ContentRenderer, ContentType};
use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::content_catalog::{
    Description, DescriptionFormat, LocalSuggestion, Lookup, Page, PageCursor, ProjectDetails,
    ProjectKind, ProjectSummary, Provider, Query, SearchSort, VersionSummary,
};
use axlauncher_core::desktop::discovery::{LookupError, lookup, suggest};
use axlauncher_core::desktop::events::DesktopEvents;
use axlauncher_scheduler::{FrontendScheduler, UiKey};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{Context, Entity, InputEvent, InputState, Window};
use futures::channel::oneshot;

use crate::i18n::tr;
use crate::project_content;
use crate::ui_scheduler::{submit_latest_window_reply, ui_scheduler};

mod download;
mod instance;
mod kind_picker;
mod modpack;
pub(crate) use instance::{InstanceChoice, InstanceSearch};
pub(crate) use modpack::{DiscoverEvent, LinkedPack, suggest_folder};
mod pagination;
mod project_icon;
mod view;
pub(crate) use view::provider_label;

const LOOKUP: UiKey = "discover.lookup";
const SUGGESTIONS: UiKey = "discover.suggestions";
const PROVIDERS: [Provider; 2] = [Provider::Modrinth, Provider::CurseForge];
const MODES: [Mode; 3] = [Mode::Search, Mode::Project, Mode::Match];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Search,
    Project,
    Match,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProjectTab {
    Description,
    Versions,
}

pub(super) struct Discover {
    paths: Option<DataRoot>,
    events: DesktopEvents,
    provider: Provider,
    mode: Mode,
    kind_picker: kind_picker::KindPicker,
    sort: Option<SearchSort>,
    tab: ProjectTab,
    input: Entity<InputState>,
    renderer: ContentRenderer,
    request: Option<oneshot::Sender<()>>,
    scheduler: FrontendScheduler,
    inventory_scheduler: FrontendScheduler,
    context: instance::DiscoverContext,
    cart: crate::content_cart::ContentCart,
    cart_filter: Entity<InputState>,
    choices: Vec<InstanceChoice>,
    content_service: Option<axlauncher_core::desktop::content::DesktopContent>,
    output: Option<Output>,
    error: Option<String>,
    download: download::Status,
    suggestions: Vec<LocalSuggestion>,
    modpack_attempts: Entity<crate::modpacks::attempts::ModpackAttempts>,
    linked_packs: Vec<LinkedPack>,
    modpack_roots: Vec<axlauncher_core::desktop::settings::MinecraftRoot>,
    modpack_destination: Option<axlauncher_core::desktop::settings::MinecraftRoot>,
}

enum Output {
    Search {
        term: String,
        kind: Option<ProjectKind>,
        sort: Option<SearchSort>,
        page: Page<ProjectSummary>,
        remote_incomplete: bool,
        images: ContentImages,
        paged: bool,
    },
    Project(Box<ProjectOutput>),
    Matches(Vec<VersionSummary>),
}

struct ProjectOutput {
    project: ProjectSummary,
    description: Result<Option<ContentDocument>, String>,
    versions: Result<Page<VersionSummary>, String>,
    paged: bool,
}

impl Discover {
    pub(super) fn new(
        paths: Option<DataRoot>,
        events: DesktopEvents,
        attempts: Entity<crate::modpacks::attempts::ModpackAttempts>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&input, window, Self::input_event).detach();
        let provider = Provider::Modrinth;
        cx.observe(&attempts, |_, _, cx| cx.notify()).detach();
        Self {
            paths,
            events,
            provider,
            mode: Mode::Project,
            kind_picker: Self::new_kind_picker(provider, window, cx),
            sort: None,
            tab: ProjectTab::Description,
            input,
            renderer: project_content::renderer(),
            request: None,
            scheduler: ui_scheduler(cx),
            inventory_scheduler: ui_scheduler(cx),
            context: instance::DiscoverContext::Catalog,
            cart: crate::content_cart::ContentCart::default(),
            cart_filter: Self::new_cart_filter(window, cx),
            choices: Vec::new(),
            content_service: None,
            output: None,
            error: None,
            download: download::Status::default(),
            suggestions: Vec::new(),
            modpack_attempts: attempts,
            linked_packs: Vec::new(),
            modpack_roots: Vec::new(),
            modpack_destination: None,
        }
    }

    pub(super) fn set_paths(&mut self, paths: Option<DataRoot>, cx: &mut Context<'_, Self>) {
        let changed = match (self.paths.as_ref(), paths.as_ref()) {
            (Some(previous), Some(current)) => !previous.same_content_scope(current),
            (None, None) => false,
            _ => true,
        };
        self.paths = paths;
        if changed {
            self.linked_packs.clear();
            self.modpack_roots.clear();
            self.modpack_destination = None;
            self.open_catalog(cx);
            self.clear_results(cx);
        }
    }

    fn select_provider(&mut self, index: &usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(&provider) = PROVIDERS
            .get(*index)
            .filter(|&&provider| provider != self.provider)
        else {
            return;
        };
        self.set_provider(provider, window, cx);
        self.clear_results(cx);
    }

    fn set_provider(
        &mut self,
        provider: Provider,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.provider = provider;
        if self
            .sort
            .is_some_and(|sort| !sort.is_supported_by(provider))
        {
            self.sort = None;
        }
        self.refresh_kind_picker(window, cx);
    }

    fn select_mode(&mut self, index: &usize, _: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(&mode) = MODES.get(*index).filter(|&&mode| mode != self.mode) {
            self.mode = mode;
            self.clear_results(cx);
        }
    }

    fn select_sort(&mut self, index: &usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((sort, _)) = sort_options(self.provider)
            .nth(*index)
            .filter(|(sort, _)| *sort != self.sort)
        else {
            return;
        };
        self.sort = sort;
        self.clear_results(cx);
        self.submit(window, cx);
    }

    fn clear_results(&mut self, cx: &mut Context<'_, Self>) {
        self.cancel_lookup();
        self.output = None;
        self.error = None;
        self.suggestions.clear();
        cx.notify();
    }

    fn input_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            self.schedule_suggestions(window, cx);
        }
        if matches!(
            event,
            InputEvent::PressEnter {
                secondary: false,
                shift: false
            }
        ) {
            self.submit(window, cx);
        }
    }

    fn schedule_suggestions(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if self.mode != Mode::Search || self.request.is_some() {
            return;
        }
        let query = self.input.read(cx).value();
        self.suggestions.clear();
        cx.notify();
        let reply = suggest(
            &self.events,
            self.paths.clone(),
            self.provider,
            query.to_string(),
        );
        submit_latest_window_reply(
            &self.scheduler,
            SUGGESTIONS,
            reply,
            |view, result, _, _| match result {
                Ok(suggestions) => view.suggestions = suggestions,
                Err(error) => tracing::debug!(%error, "could not read content suggestions"),
            },
            window,
            cx,
        );
    }

    fn submit(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if self.request.is_some() || (self.instance_search().is_some() && self.target().is_none()) {
            return;
        }
        let input = self.input.read(cx).value();
        match query_for(self.provider, self.mode, &input, self.kind(cx), self.sort) {
            Ok(query) => self.start(query, window, cx),
            Err(key) => {
                self.error = Some(tr(cx, key).into());
                cx.notify();
            }
        }
    }

    fn cancel(&mut self, cx: &mut Context<'_, Self>) {
        self.cancel_lookup();
        cx.notify();
    }

    fn cancel_lookup(&mut self) {
        self.request = None;
        self.scheduler.cancel_pending();
    }

    fn start(&mut self, mut query: Query, window: &Window, cx: &mut Context<'_, Self>) {
        self.scheduler.cancel_pending();
        self.suggestions.clear();
        if let Query::Search { target, kind, .. } = &mut query
            && self.instance_search().is_some()
        {
            *target = self.search_target().map(|(_, target)| target.clone());
            *kind = self
                .search_target()
                .and_then(|(destination, _)| ProjectKind::for_resource(*destination));
        }
        self.error = None;
        let (sender, cancellation) = oneshot::channel();
        self.request = Some(sender);
        let cancelled = async move {
            match cancellation.await {
                Ok(()) | Err(oneshot::Canceled) => (),
            }
        };
        let reply = lookup(
            &self.events,
            self.paths.clone(),
            self.provider,
            query.clone(),
            cancelled,
        );
        submit_latest_window_reply(
            &self.scheduler,
            LOOKUP,
            reply,
            move |view, response, _, cx| {
                view.finish(query, response, cx);
            },
            window,
            cx,
        );
        cx.notify();
    }

    fn finish(
        &mut self,
        query: Query,
        response: Result<Lookup, LookupError>,
        cx: &mut Context<'_, Self>,
    ) {
        self.request = None;
        match response {
            Ok(result) => self.show_results(query, result, cx),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn show_results(&mut self, query: Query, result: Lookup, cx: &mut Context<'_, Self>) {
        match (query, result) {
            (
                Query::Search {
                    term,
                    kind,
                    sort,
                    cursor,
                    ..
                },
                Lookup::Search {
                    page,
                    remote_incomplete,
                },
            ) => {
                self.output = Some(Output::Search {
                    term,
                    kind,
                    sort,
                    page,
                    remote_incomplete,
                    images: self.renderer.images(cx),
                    paged: cursor.is_some(),
                });
            }
            (Query::Project { .. }, Lookup::Project(project)) => self.show_project(*project, cx),
            (Query::Versions { cursor, .. }, Lookup::Versions(versions)) => {
                self.show_version_page(versions, cursor.is_some())
            }
            (Query::Match { .. }, Lookup::Matches(matches)) => {
                self.output = Some(Output::Matches(matches))
            }
            _ => self.error = Some(tr(cx, "discover.invalid-result").into()),
        }
    }

    fn show_version_page(&mut self, versions: Page<VersionSummary>, paged: bool) {
        if let Some(Output::Project(project)) = &mut self.output {
            project.versions = Ok(versions);
            project.paged = paged;
        }
    }

    fn select_tab(&mut self, index: &usize, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.tab = if *index == 0 {
            ProjectTab::Description
        } else {
            ProjectTab::Versions
        };
        cx.notify();
    }

    fn show_project(&mut self, details: ProjectDetails, cx: &mut Context<'_, Self>) {
        self.tab = ProjectTab::Description;
        let description = details
            .description
            .map(|description| self.document(description, cx));
        self.output = Some(Output::Project(Box::new(ProjectOutput {
            project: details.project,
            description,
            versions: details.versions,
            paged: false,
        })));
    }

    fn document(
        &self,
        description: Description,
        cx: &mut Context<'_, Self>,
    ) -> Option<ContentDocument> {
        if description.source.trim().is_empty() {
            return None;
        }
        let kind = match description.format {
            DescriptionFormat::Markdown => ContentType::Markdown,
            DescriptionFormat::Html => ContentType::Html,
        };
        Some(
            self.renderer
                .document(kind, &description.source, description.base_url, cx),
        )
    }

    fn project(&mut self, key: String, window: &Window, cx: &mut Context<'_, Self>) {
        self.start(Query::Project { key, kind: None }, window, cx);
    }

    pub(crate) fn open_project(
        &mut self,
        provider: Provider,
        key: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.clear_results(cx);
        if provider != self.provider {
            self.set_provider(provider, window, cx);
        }
        self.mode = Mode::Project;
        self.input
            .update(cx, |input, cx| input.set_value(key.clone(), window, cx));
        self.project(key, window, cx);
    }
}

#[path = "discover/query.rs"]
mod query;
use query::{query_for, sort_options};

#[cfg(test)]
#[path = "../../../tests/frontend/app/src/discover.rs"]
mod tests;
