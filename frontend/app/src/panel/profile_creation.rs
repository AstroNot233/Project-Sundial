// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Version selection and catalog queries for the instance creation form.

use axlauncher_core::desktop::data::GameSelection;
use axlauncher_core::desktop::events::DesktopEvents;
use axlauncher_core::desktop::installation::InstallState;
use axlauncher_core::desktop::launching::{self, LoaderBuild, LoaderKind, MinecraftCatalog};
use axlauncher_core::desktop::settings::{DownloadOptions, LauncherLanguage, MinecraftRoot};
use axlauncher_ui::component::IndexPath;
use axlauncher_ui::{
    App, AppContext, AsyncWindowContext, Context, Entity, EventEmitter, InputEvent, InputState,
    SearchableVec, SelectEvent, SelectState, SharedString, Task, WeakEntity, Window,
};

use crate::i18n::{language, text};
use crate::modpacks::destination::Destination;

mod choices;
mod destination;
mod minecraft;
mod modpack_import;
mod view;

use choices::{Choice, loader_build_choices, loader_choices};

const AUTOMATIC: &str = "";

type Picker = SelectState<SearchableVec<Choice>>;
type ChoiceEvent = SelectEvent<SearchableVec<Choice>>;

#[derive(Default)]
enum CatalogStatus {
    #[default]
    Idle,
    Loading,
    Ready,
    Empty,
    Failed(String),
}

#[derive(Default)]
struct LoaderCatalog {
    revision: u64,
    status: CatalogStatus,
    versions: Vec<LoaderBuild>,
    /// Dropping the pending request cancels its catalog query.
    request: Option<Task<()>>,
}

impl LoaderCatalog {
    fn restart(&mut self) -> u64 {
        self.revision += 1;
        self.status = CatalogStatus::Idle;
        self.versions.clear();
        self.request = None;
        self.revision
    }

    fn accepts(&self, revision: u64) -> bool {
        self.revision == revision && matches!(self.status, CatalogStatus::Loading)
    }

    fn loading(&mut self, request: Task<()>) {
        self.status = CatalogStatus::Loading;
        self.request = Some(request);
    }

    fn is_ready(&self) -> bool {
        matches!(self.status, CatalogStatus::Ready)
    }

    fn build_choices(
        &self,
        kind: Option<LoaderKind>,
        language: LauncherLanguage,
    ) -> Option<SearchableVec<Choice>> {
        self.is_ready()
            .then(|| loader_build_choices(kind, &self.versions, language))
    }

    fn ready(&mut self, versions: Vec<LoaderBuild>) {
        self.versions = versions;
        self.status = CatalogStatus::Ready;
    }

    fn empty(&mut self) {
        self.status = CatalogStatus::Empty;
    }

    fn failed(&mut self, error: String) {
        self.status = CatalogStatus::Failed(error);
    }
}

pub(super) struct ProfileRequested {
    pub(super) name: String,
    pub(super) game: GameSelection,
    pub(super) root: Option<MinecraftRoot>,
}

pub(super) struct BrowseCreationDirectory;

pub(super) struct ProfileCreation {
    name: Entity<InputState>,
    minecraft: Entity<Picker>,
    loader: Entity<Picker>,
    loader_version: Entity<Picker>,
    manual_game: Entity<InputState>,
    manual_build: Entity<InputState>,
    manual: bool,
    minecraft_status: CatalogStatus,
    minecraft_catalog: Option<MinecraftCatalog>,
    loader_catalog: LoaderCatalog,
    destination: Destination,
    directory_editing: bool,
    install_progress: Option<InstallState>,
    enabled: bool,
    upgrading: bool,
    options: DownloadOptions,
    events: DesktopEvents,
}

impl EventEmitter<ProfileRequested> for ProfileCreation {}
impl EventEmitter<BrowseCreationDirectory> for ProfileCreation {}

impl ProfileCreation {
    pub(super) fn new(
        enabled: bool,
        options: DownloadOptions,
        events: DesktopEvents,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx));
        let manual_game = cx.new(|cx| InputState::new(window, cx).placeholder("e.g. 1.21.11"));
        let manual_build = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(text(language(cx), "instances.create.loader.automatic"))
        });
        let minecraft = cx.new(|cx| {
            SelectState::new(SearchableVec::new(vec![]), None, window, cx).searchable(true)
        });
        let loader = cx.new(|cx| {
            SelectState::new(
                loader_choices(language(cx)),
                Some(IndexPath::default()),
                window,
                cx,
            )
        });
        let loader_version = cx.new(|cx| {
            SelectState::new(SearchableVec::new(vec![]), None, window, cx).searchable(true)
        });
        let destination = Destination::new(window, cx);
        for input in [&name, &manual_build] {
            cx.subscribe(input, Self::profile_text_changed).detach();
        }
        cx.subscribe_in(&manual_game, window, Self::manual_game_changed)
            .detach();
        for picker in [&minecraft, &loader] {
            cx.subscribe_in(picker, window, Self::profile_version_changed)
                .detach();
        }
        cx.subscribe(&loader_version, |_, _, _: &ChoiceEvent, cx| cx.notify())
            .detach();
        let mut form = Self {
            name,
            minecraft,
            loader,
            loader_version,
            manual_game,
            manual_build,
            manual: false,
            minecraft_status: CatalogStatus::Idle,
            minecraft_catalog: None,
            loader_catalog: LoaderCatalog::default(),
            destination,
            directory_editing: false,
            install_progress: None,
            enabled,
            upgrading: false,
            options,
            events,
        };
        form.load_minecraft_versions(window, cx);
        form
    }

    pub(super) fn configure_upgrade(
        &mut self,
        name: String,
        game: &GameSelection,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.upgrading = true;
        self.name
            .update(cx, |input, cx| input.set_value(name, window, cx));
        self.manual_game.update(cx, |input, cx| {
            input.set_value(game.minecraft().to_owned(), window, cx);
        });
        let Some(kind) = game.loader().and_then(|(kind, _)| LoaderKind::parse(kind)) else {
            return;
        };
        let kind = SharedString::from(kind.as_str());
        self.loader.update(cx, |picker, cx| {
            picker.set_selected_value(&kind, window, cx)
        });
    }

    pub(super) fn configure(
        &mut self,
        enabled: bool,
        options: DownloadOptions,
        cx: &mut Context<'_, Self>,
    ) {
        self.options = options;
        if self.enabled != enabled {
            self.enabled = enabled;
            cx.notify();
        }
    }

    fn select_directory(&self, root: &MinecraftRoot, window: &mut Window, cx: &mut App) -> bool {
        self.destination.select(root, window, cx)
    }

    fn loader_kind(&self, cx: &App) -> Option<LoaderKind> {
        LoaderKind::parse(self.loader.read(cx).selected_value()?.as_ref())
    }

    fn profile(&self, cx: &App) -> Option<(String, GameSelection)> {
        let name = self.name.read(cx).value();
        let name = nonempty(&name)?.to_owned();
        let minecraft = if self.manual {
            self.manual_game.read(cx).value()
        } else {
            self.minecraft.read(cx).selected_value()?.clone()
        };
        let game = GameSelection::new(nonempty(&minecraft)?);
        let Some(kind) = self.loader_kind(cx) else {
            return Some((name, game));
        };
        let build = if self.manual {
            self.manual_build.read(cx).value()
        } else {
            self.loader_version.read(cx).selected_value()?.clone()
        };
        Some((
            name,
            game.with_loader(kind.as_str(), nonempty(&build).map(str::to_owned)),
        ))
    }

    fn submit(&self, cx: &mut Context<'_, Self>) {
        if self.enabled
            && self.install_progress.is_none()
            && !self.directory_editing
            && let Some((name, game)) = self.profile(cx)
        {
            cx.emit(ProfileRequested {
                name,
                game,
                root: self.destination.selected(cx),
            });
        }
    }

    fn profile_text_changed(
        &mut self,
        _: Entity<InputState>,
        event: &InputEvent,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            cx.notify();
        }
    }

    pub(super) fn refresh_language(&self, window: &mut Window, cx: &mut App) {
        let language = language(cx);
        self.loader.update(cx, |picker, cx| {
            picker.set_items(loader_choices(language), window, cx);
        });
        self.manual_build.update(cx, |input, cx| {
            input.set_placeholder(
                text(language, "instances.create.loader.automatic"),
                window,
                cx,
            );
        });
        self.refresh_minecraft_labels(language, window, cx);
        self.refresh_loader_build_labels(language, window, cx);
        self.destination.refresh_labels(window, cx);
    }

    fn refresh_loader_build_labels(
        &self,
        language: LauncherLanguage,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(items) = self
            .loader_catalog
            .build_choices(self.loader_kind(cx), language)
        else {
            return;
        };
        self.loader_version.update(cx, |picker, cx| {
            picker.set_items(items, window, cx);
        });
    }

    fn profile_version_changed(
        &mut self,
        _: &Entity<Picker>,
        _: &ChoiceEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.manual {
            self.clear_manual_loader_build(window, cx);
            return;
        }
        self.load_loader_versions(window, cx);
    }

    fn manual_game_changed(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            self.clear_manual_loader_build(window, cx);
        }
    }

    fn clear_manual_loader_build(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.manual_build
            .update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    fn load_loader_versions(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let revision = self.loader_catalog.restart();
        self.loader_version.update(cx, |picker, cx| {
            picker.set_items(SearchableVec::new(vec![]), window, cx);
        });
        cx.notify();
        let (false, Some(kind), Some(game)) = (
            self.manual,
            self.loader_kind(cx),
            self.minecraft.read(cx).selected_value().cloned(),
        ) else {
            return;
        };
        let reply =
            launching::loader_versions(&self.events, self.options.clone(), kind, game.to_string());
        let request = cx.spawn_in(window, async move |view, cx| {
            Self::complete_loader_request(
                view,
                cx,
                revision,
                reply.await.map_err(|error| error.to_string()),
            );
        });
        self.loader_catalog.loading(request);
    }

    fn set_loader_versions(
        &mut self,
        revision: u64,
        result: Result<Vec<LoaderBuild>, String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.loader_catalog.accepts(revision) {
            return;
        }
        match result {
            Ok(versions) if versions.is_empty() => self.loader_catalog.empty(),
            Ok(versions) => {
                let automatic = SharedString::from(AUTOMATIC);
                let items = loader_build_choices(self.loader_kind(cx), &versions, language(cx));
                set_picker(&self.loader_version, items, &automatic, window, cx);
                self.loader_catalog.ready(versions);
            }
            Err(error) => self.loader_catalog.failed(error),
        }
        cx.notify();
    }

    fn toggle_manual_versions(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.manual = !self.manual;
        if self.manual {
            copy_selection(&self.minecraft, &self.manual_game, window, cx);
            copy_selection(&self.loader_version, &self.manual_build, window, cx);
            self.load_loader_versions(window, cx);
            return;
        }
        if !matches!(self.minecraft_status, CatalogStatus::Ready) {
            self.load_minecraft_versions(window, cx);
        }
        self.restore_manual_game(window, cx);
        self.load_loader_versions(window, cx);
    }

    fn restore_manual_game(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let game = self.manual_game.read(cx).value();
        let Some(game) = nonempty(&game) else {
            return;
        };
        let game = SharedString::from(game.to_owned());
        self.minecraft.update(cx, |picker, cx| {
            picker.set_selected_value(&game, window, cx)
        });
    }

    fn complete_loader_request(
        view: WeakEntity<Self>,
        cx: &mut AsyncWindowContext,
        revision: u64,
        result: Result<Vec<LoaderBuild>, String>,
    ) {
        let _ = view.update_in(cx, |view, window, cx| {
            view.set_loader_versions(revision, result, window, cx)
        });
    }
}

fn set_picker(
    picker: &Entity<Picker>,
    items: SearchableVec<Choice>,
    value: &SharedString,
    window: &mut Window,
    cx: &mut App,
) {
    picker.update(cx, |picker, cx| {
        picker.set_items(items, window, cx);
        picker.set_selected_value(value, window, cx);
    });
}

fn copy_selection(
    picker: &Entity<Picker>,
    input: &Entity<InputState>,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(value) = picker.read(cx).selected_value().cloned() {
        input.update(cx, |input, cx| input.set_value(value, window, cx));
    }
}

fn nonempty(value: &str) -> Option<&str> {
    let value = value.trim();
    (!value.is_empty()).then_some(value)
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/panel/profile_creation.rs"]
mod tests;
