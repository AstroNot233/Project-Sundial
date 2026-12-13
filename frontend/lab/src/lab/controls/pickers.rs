// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! The configuration card's edition, version and depth pickers.

use super::{EDITIONS, ELEVATIONS, Lab, features};
use crate::i18n::tr;
use axlauncher_core::desktop::seed_map::{Dimension, InvalidSlice, WORLD_LIMIT, World, versions};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{App, Context, Entity, IndexPath, InputEvent, InputState, SelectState, Window};

pub(super) fn dimension_label(dimension: Dimension, cx: &App) -> &'static str {
    match dimension {
        Dimension::Overworld => tr(cx, "seed-map.dimension.overworld"),
        Dimension::Nether => tr(cx, "seed-map.dimension.nether"),
        Dimension::End => tr(cx, "seed-map.dimension.end"),
    }
}

/// Labels the three fixed map depths like the original picker.
pub(super) fn depth_label(elevation: i32, cx: &App) -> String {
    let key = match elevation {
        16 => "seed-map.elevation.shallow-underground",
        -32 => "seed-map.elevation.deep-underground",
        _ => "seed-map.elevation.surface",
    };
    format!("{} (Y={elevation})", tr(cx, key))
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
            self.elevation
        } else {
            ELEVATIONS[0]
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
        let large = crate::i18n::tr(cx, EDITIONS[1]);
        self.edition
            .read(cx)
            .selected_value()
            .is_some_and(|label| label == large)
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

    pub(super) fn depth_picker(
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<SelectState<Vec<String>>> {
        let depth = cx.new(|cx| {
            let labels = ELEVATIONS.map(|y| depth_label(y, cx)).to_vec();
            SelectState::new(labels, Some(IndexPath::default()), window, cx)
        });
        cx.subscribe(&depth, Self::depth_event).detach();
        depth
    }

    pub(super) fn edition_picker(
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Entity<SelectState<Vec<String>>> {
        let edition = cx.new(|cx| {
            let labels = EDITIONS
                .map(|key| crate::i18n::tr(cx, key).to_owned())
                .to_vec();
            SelectState::new(labels, Some(IndexPath::default()), window, cx)
        });
        cx.subscribe(
            &edition,
            |this, _, _: &axlauncher_ui::SelectEvent<Vec<String>>, cx| this.generate(cx),
        )
        .detach();
        edition
    }

    pub(super) fn depth_event(
        &mut self,
        depth: Entity<SelectState<Vec<String>>>,
        _: &axlauncher_ui::SelectEvent<Vec<String>>,
        cx: &mut Context<'_, Self>,
    ) {
        let chosen = depth.read(cx).selected_value().cloned();
        let picked = ELEVATIONS
            .into_iter()
            .find(|&y| chosen.as_deref() == Some(depth_label(y, cx).as_str()));
        if let Some(elevation) = picked {
            self.elevation = elevation;
            self.generate(cx);
        }
    }
}
