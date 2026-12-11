// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Request and result state for the Discover page.

use axlauncher_content_render::{ContentDocument, ContentImages, ContentRenderer};
use axlauncher_core::desktop::bootstrap::DataRoot;
use axlauncher_core::desktop::content_catalog::{
    LocalSuggestion, Lookup, Page, PageCursor, ProjectDetails, ProjectKind, ProjectSummary,
    Provider, Query, SearchOrder, SearchScope, SourceStatus, VersionSummary,
};
use axlauncher_core::desktop::discovery::{LookupError, lookup, suggest};
use axlauncher_core::desktop::events::DesktopEvents;
use axlauncher_scheduler::{FrontendScheduler, UiKey};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{Context, Entity, InputEvent, InputState, Window};
use futures::channel::oneshot;

use crate::i18n::tr;
use crate::project_content::{self, provider_label};
use crate::ui_scheduler::{submit_latest_window_reply, ui_scheduler};

mod cart_panel;
mod download;
mod instance;
mod kind_picker;
mod modpack;
pub(crate) use instance::{InstanceChoice, InstanceSearch};
pub(crate) use modpack::{DiscoverEvent, LinkedPack};
mod pagination;
mod project_icon;
mod project_labels;
mod scope;
mod toolbar;
mod view;

const LOOKUP: UiKey = "discover.lookup";
const SUGGESTIONS: UiKey = "discover.suggestions";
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
    scope: SearchScope,
    project_scope: Option<SearchScope>,
    mode: Mode,
    kind_picker: kind_picker::KindPicker,
    order: SearchOrder,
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
    linked_packs: Vec<LinkedPack>,
}

enum Output {
    Search {
        term: String,
        kind: ProjectKind,
        order: SearchOrder,
        page: Page<ProjectSummary>,
        sources: Vec<(Provider, SourceStatus)>,
        images: ContentImages,
        paged: bool,
    },
    Project(Box<ProjectOutput>),
    Matches {
        provider: Provider,
        versions: Vec<VersionSummary>,
    },
}

struct ProjectOutput {
    project: ProjectSummary,
    counterpart: Option<ProjectSummary>,
    description: Result<Option<ContentDocument>, String>,
    versions: Result<Page<VersionSummary>, String>,
    paged: bool,
}

impl Discover {
    pub(super) fn new(
        paths: Option<DataRoot>,
        events: DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&input, window, Self::input_event).detach();
        let scope = SearchScope::All;
        Self {
            paths,
            events,
            scope,
            project_scope: None,
            mode: Mode::Search,
            kind_picker: Self::new_kind_picker(scope, window, cx),
            order: SearchOrder::Automatic,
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
            linked_packs: Vec::new(),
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
            self.open_catalog(cx);
            self.clear_results(cx);
        }
    }

    fn lookup_scope(&self) -> SearchScope {
        if self.mode == Mode::Project {
            self.project_scope.unwrap_or(self.scope)
        } else {
            self.scope
        }
    }

    fn set_scope(&mut self, scope: SearchScope, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.mode == Mode::Project {
            self.project_scope = Some(scope);
        } else {
            self.scope = scope;
        }
        self.refresh_kind_picker(window, cx);
    }

    fn select_sort(&mut self, index: &usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((order, _)) = sort_options()
            .nth(*index)
            .filter(|(order, _)| *order != self.order)
        else {
            return;
        };
        self.order = order;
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
        if self.mode != Mode::Search
            || self.request.is_some()
            || self.scope == SearchScope::Only(Provider::BbsMc)
        {
            return;
        }
        let query = self.input.read(cx).value();
        self.suggestions.clear();
        cx.notify();
        let reply = suggest(
            &self.events,
            self.paths.clone(),
            self.scope,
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
        match self.input_query(cx) {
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

    fn input_query(&self, cx: &axlauncher_ui::App) -> Result<Query, &'static str> {
        let input = self.input.read(cx).value();
        query_for(
            self.lookup_scope(),
            self.mode,
            &input,
            self.kind(cx),
            self.order,
        )
    }

    fn start(&mut self, mut query: Query, window: &Window, cx: &mut Context<'_, Self>) {
        self.scheduler.cancel_pending();
        self.suggestions.clear();
        if let Query::Search { target, kind, .. } = &mut query
            && let Some(instance_kind) = self
                .target()
                .and_then(|(destination, _)| ProjectKind::for_resource(*destination))
        {
            *target = self.search_target().map(|(_, target)| target.clone());
            *kind = instance_kind;
        }
        self.error = None;
        let (sender, cancellation) = oneshot::channel();
        self.request = Some(sender);
        let cancelled = async move {
            match cancellation.await {
                Ok(()) | Err(oneshot::Canceled) => (),
            }
        };
        let reply = lookup(&self.events, self.paths.clone(), query.clone(), cancelled);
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
                    order,
                    cursor,
                    ..
                },
                Lookup::Search { page, sources },
            ) => {
                self.output = Some(Output::Search {
                    term,
                    kind,
                    order,
                    page,
                    sources,
                    images: self.renderer.images(cx),
                    paged: cursor.is_some(),
                });
            }
            (Query::Project { .. }, Lookup::Project(project)) => self.show_project(*project, cx),
            (Query::Versions { cursor, .. }, Lookup::Versions(versions)) => {
                self.show_version_page(versions, cursor.is_some())
            }
            (Query::Match { provider, .. }, Lookup::Matches(versions)) => {
                self.output = Some(Output::Matches { provider, versions })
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
        let switching = matches!(&self.output, Some(Output::Project(previous))
            if previous.project.counterpart.as_ref().is_some_and(|(source, id)|
                *source == details.project.source && *id == details.project.id));
        if !switching {
            self.tab = ProjectTab::Description;
        }
        let description = details
            .description
            .map(|description| project_content::document(&self.renderer, description, cx));
        self.output = Some(Output::Project(Box::new(ProjectOutput {
            project: details.project,
            counterpart: details.counterpart,
            description,
            versions: details.versions,
            paged: false,
        })));
    }

    fn project(
        &mut self,
        provider: Provider,
        key: String,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.start(
            Query::Project {
                provider,
                key,
                kind: None,
            },
            window,
            cx,
        );
    }

    pub(crate) fn open_project(
        &mut self,
        provider: Provider,
        key: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.clear_results(cx);
        self.mode = Mode::Project;
        self.set_project_query(provider, &key, window, cx);
        self.project(provider, key, window, cx);
    }

    fn set_project_query(
        &mut self,
        provider: Provider,
        key: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.set_scope(SearchScope::Only(provider), window, cx);
        self.input
            .update(cx, |input, cx| input.set_value(key.to_owned(), window, cx));
    }
}

#[path = "discover/query.rs"]
mod query;
use query::{query_for, sort_options};

#[cfg(test)]
#[path = "../../../tests/frontend/app/src/discover.rs"]
mod tests;
