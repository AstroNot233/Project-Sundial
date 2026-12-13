// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The lab's tool picker, as the original lab index; entering a tool shows it in place.

mod view;

use super::lab::Lab;
use crate::i18n::tr;
use crate::picker::{OptionLabel, Picker};
use axlauncher_core::desktop::data::DataRoot;
use axlauncher_ui::{
    App, AppContext, Context, Entity, IndexPath, InputEvent, InputState, RenderImage, SelectEvent,
    SelectState, Window,
};
use image::Frame;
use std::{collections::BTreeSet, sync::Arc};

const COVER: &[u8] = include_bytes!("lab/icons/seed-map-cover.webp");
const COVER_WIDTH: f32 = 224.;
const COVER_HEIGHT: f32 = 112.;
const FILTER_WIDTH: f32 = 192.;

/// Tools the lab offers; only the seed map has moved to this launcher so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Tool {
    SeedMap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Category {
    Creation,
    Maintenance,
    World,
}

const TOOLS: [Tool; 1] = [Tool::SeedMap];
const CATEGORIES: [Option<Category>; 4] = [
    None,
    Some(Category::Creation),
    Some(Category::Maintenance),
    Some(Category::World),
];
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum FavoriteFilter {
    #[default]
    All,
    Favorite,
    NotFavorite,
}

impl Tool {
    fn title_key(self) -> &'static str {
        match self {
            Self::SeedMap => "seed-map.title",
        }
    }

    fn description_key(self) -> &'static str {
        match self {
            Self::SeedMap => "lab.seed-map.description",
        }
    }

    fn category(self) -> Category {
        match self {
            Self::SeedMap => Category::World,
        }
    }
}

fn category_key(category: Option<Category>) -> &'static str {
    match category {
        None => "lab.category.all",
        Some(Category::Creation) => "lab.category.creation",
        Some(Category::Maintenance) => "lab.category.maintenance",
        Some(Category::World) => "lab.category.world",
    }
}

pub struct LabHome {
    tool: Option<Tool>,
    seed_map: Entity<Lab>,
    root: Option<DataRoot>,
    search: Entity<InputState>,
    category: Picker<Option<Category>>,
    favorite_filter: Picker<FavoriteFilter>,
    favorites: BTreeSet<Tool>,
    cover: Option<Arc<RenderImage>>,
}

fn category_options(cx: &App) -> Vec<OptionLabel<Option<Category>>> {
    CATEGORIES
        .into_iter()
        .map(|category| OptionLabel::new(category, tr(cx, category_key(category))))
        .collect()
}

fn favorite_options(cx: &App) -> Vec<OptionLabel<FavoriteFilter>> {
    [
        (FavoriteFilter::All, "lab.favorite-filter.all"),
        (FavoriteFilter::Favorite, "lab.favorite-filter.favorite"),
        (
            FavoriteFilter::NotFavorite,
            "lab.favorite-filter.unfavorite",
        ),
    ]
    .into_iter()
    .map(|(filter, key)| OptionLabel::new(filter, tr(cx, key)))
    .collect()
}

fn picker<T: Clone + PartialEq + 'static>(
    options: Vec<OptionLabel<T>>,
    window: &mut Window,
    cx: &mut Context<'_, LabHome>,
) -> Picker<T> {
    let state = cx.new(|cx| SelectState::new(options, Some(IndexPath::default()), window, cx));
    cx.subscribe(&state, |_, _, _: &SelectEvent<_>, cx| cx.notify())
        .detach();
    state
}

fn cover() -> Option<Arc<RenderImage>> {
    let decoded = image::load_from_memory(COVER)
        .inspect_err(|error| tracing::warn!(%error, "Could not decode the seed map cover"))
        .ok()?;
    let mut pixels = decoded.into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

impl LabHome {
    pub fn new(window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr(cx, "lab.search")));
        cx.subscribe(&search, Self::search_event).detach();
        Self {
            tool: None,
            seed_map: cx.new(|cx| Lab::new(window, cx)),
            root: None,
            search,
            category: picker(category_options(cx), window, cx),
            favorite_filter: picker(favorite_options(cx), window, cx),
            favorites: BTreeSet::new(),
            cover: cover(),
        }
    }

    /// The retained Lab views use the shell's newly selected language.
    pub fn refresh_language(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.category.update(cx, |picker, cx| {
            picker.set_items(category_options(cx), window, cx);
        });
        self.favorite_filter.update(cx, |picker, cx| {
            picker.set_items(favorite_options(cx), window, cx);
        });
        self.seed_map
            .update(cx, |lab, cx| lab.refresh_language(window, cx));
        cx.notify();
    }

    fn search_event(
        &mut self,
        _: Entity<InputState>,
        event: &InputEvent,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(event, InputEvent::Change) {
            cx.notify();
        }
    }

    pub fn open(&mut self, root: Option<DataRoot>, cx: &mut Context<'_, Self>) {
        self.root = root.clone();
        if self.tool == Some(Tool::SeedMap) {
            self.seed_map.update(cx, |lab, cx| lab.open(root, cx));
        }
    }

    pub fn close(&mut self, cx: &mut App) {
        self.seed_map.update(cx, Lab::close);
    }

    fn enter(&mut self, tool: Tool, cx: &mut Context<'_, Self>) {
        self.tool = Some(tool);
        let root = self.root.clone();
        self.seed_map.update(cx, |lab, cx| lab.open(root, cx));
        cx.notify();
    }

    fn back(&mut self, cx: &mut Context<'_, Self>) {
        self.tool = None;
        self.close(cx);
        cx.notify();
    }

    fn toggle_favorite(&mut self, tool: Tool, cx: &mut Context<'_, Self>) {
        if !self.favorites.remove(&tool) {
            self.favorites.insert(tool);
        }
        cx.notify();
    }

    fn favorite_filter(&self, cx: &App) -> FavoriteFilter {
        self.favorite_filter
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or_default()
    }

    /// Tools matching the search and both filters, favorites first.
    fn visible(&self, cx: &App) -> Vec<Tool> {
        let query = self.search.read(cx).value().trim().to_lowercase();
        let category = self.category.read(cx).selected_value().copied().flatten();
        let favorite_filter = self.favorite_filter(cx);
        let mut tools = TOOLS
            .into_iter()
            .filter(|tool| category.is_none_or(|category| tool.category() == category))
            .filter(|tool| match favorite_filter {
                FavoriteFilter::Favorite => self.favorites.contains(tool),
                FavoriteFilter::NotFavorite => !self.favorites.contains(tool),
                FavoriteFilter::All => true,
            })
            .filter(|tool| {
                let text = format!(
                    "{} {}",
                    tr(cx, tool.title_key()),
                    tr(cx, tool.description_key())
                );
                query.is_empty() || text.to_lowercase().contains(&query)
            })
            .collect::<Vec<_>>();
        tools.sort_by_key(|tool| !self.favorites.contains(tool));
        tools
    }
}

#[cfg(test)]
#[path = "../../../tests/frontend/lab/src/lab_home.rs"]
mod tests;
