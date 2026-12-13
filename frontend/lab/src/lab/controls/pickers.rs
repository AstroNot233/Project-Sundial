// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The configuration card's edition, version and depth pickers.

use super::{Lab, features};
use crate::i18n::tr;
use crate::picker::{OptionLabel, Picker};
use axlauncher_core::desktop::seed_map::{Dimension, InvalidSlice, WORLD_LIMIT, World, versions};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    App, Context, Entity, IndexPath, InputEvent, InputState, SelectEvent, SelectState, Window,
};

pub(super) fn dimension_label(dimension: Dimension, cx: &App) -> &'static str {
    match dimension {
        Dimension::Overworld => tr(cx, "seed-map.dimension.overworld"),
        Dimension::Nether => tr(cx, "seed-map.dimension.nether"),
        Dimension::End => tr(cx, "seed-map.dimension.end"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Edition {
    Java,
    LargeBiomes,
}

const SURFACE_Y: i32 = 128;

fn edition_options(cx: &App) -> Vec<OptionLabel<Edition>> {
    [
        (Edition::Java, "seed-map.edition.java"),
        (Edition::LargeBiomes, "seed-map.edition.java-large-biomes"),
    ]
    .into_iter()
    .map(|(edition, key)| OptionLabel::new(edition, tr(cx, key)))
    .collect()
}

fn depth_options(cx: &App) -> Vec<OptionLabel<i32>> {
    [
        (SURFACE_Y, "seed-map.elevation.surface"),
        (16, "seed-map.elevation.shallow-underground"),
        (-32, "seed-map.elevation.deep-underground"),
    ]
    .into_iter()
    .map(|(y, key)| OptionLabel::new(y, format!("{} (Y={y})", tr(cx, key))))
    .collect()
}

impl Lab {
    pub(super) fn search_field(
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<InputState> {
        let search = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&search, Self::search_event).detach();
        search
    }

    pub(super) fn field(
        value: &'static str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<InputState> {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(value));
        cx.subscribe(&input, Self::input_event).detach();
        input
    }

    fn input_event(
        &mut self,
        _: Entity<InputState>,
        event: &InputEvent,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(event, InputEvent::PressEnter { .. }) {
            self.generate(cx);
        }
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

    pub(super) fn request(&self, cx: &App) -> Result<(World, [i32; 2]), InvalidSlice> {
        let [x, z] = self.coordinates.each_ref().map(|field| {
            field
                .read(cx)
                .value()
                .trim()
                .parse::<i32>()
                .map_err(|_| InvalidSlice::Coordinates)
        });
        let center = [x?, z?];
        if center
            .iter()
            .any(|v| !(-WORLD_LIMIT..=WORLD_LIMIT).contains(v))
        {
            return Err(InvalidSlice::Coordinates);
        }
        let version = self
            .version
            .read(cx)
            .selected_value()
            .ok_or(InvalidSlice::Version)?;
        let elevation = if self.dimension == Dimension::Overworld {
            self.depth
                .read(cx)
                .selected_value()
                .copied()
                .unwrap_or(SURFACE_Y)
        } else {
            SURFACE_Y
        };
        let world = World::new(
            &self.seed.read(cx).value(),
            version,
            self.dimension,
            elevation,
        )?
        .with_terrain(self.terrain, self.contours)
        .with_layers(features::visible(self.layers, self.dimension))
        .with_large_biomes(self.large_biomes(cx));
        Ok((world, center))
    }

    /// Whether the edition picker selects Large Biomes.
    pub(super) fn large_biomes(&self, cx: &App) -> bool {
        self.edition.read(cx).selected_value() == Some(&Edition::LargeBiomes)
    }

    pub(super) fn version_picker(
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<SelectState<Vec<&'static str>>> {
        let version =
            cx.new(|cx| SelectState::new(versions(), Some(IndexPath::default()), window, cx));
        cx.subscribe(
            &version,
            |this, _, _: &axlauncher_ui::SelectEvent<Vec<&'static str>>, cx| this.generate(cx),
        )
        .detach();
        version
    }

    pub(super) fn depth_picker(window: &mut Window, cx: &mut Context<'_, Self>) -> Picker<i32> {
        let depth = cx
            .new(|cx| SelectState::new(depth_options(cx), Some(IndexPath::default()), window, cx));
        cx.subscribe(&depth, Self::configuration_confirmed).detach();
        depth
    }

    pub(super) fn edition_picker(
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Picker<Edition> {
        let edition = cx.new(|cx| {
            SelectState::new(edition_options(cx), Some(IndexPath::default()), window, cx)
        });
        cx.subscribe(&edition, Self::configuration_confirmed)
            .detach();
        edition
    }

    fn configuration_confirmed<T: Clone + PartialEq + 'static>(
        &mut self,
        _: Picker<T>,
        event: &SelectEvent<Vec<OptionLabel<T>>>,
        cx: &mut Context<'_, Self>,
    ) {
        if matches!(event, SelectEvent::Confirm(Some(_))) {
            self.generate(cx);
        }
    }

    pub(super) fn refresh_configuration_labels(&self, window: &mut Window, cx: &mut App) {
        self.edition.update(cx, |picker, cx| {
            picker.set_items(edition_options(cx), window, cx);
        });
        self.depth.update(cx, |picker, cx| {
            picker.set_items(depth_options(cx), window, cx);
        });
    }
}
