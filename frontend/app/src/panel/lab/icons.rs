// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{Feature, InvalidSlice, Lab};
use axlauncher_core::desktop::seed_map::Marker;
use axlauncher_ui::RenderImage;
use axlauncher_ui::{AppContext, Context};
use image::{Frame, Rgba, RgbaImage, imageops};
use std::{collections::HashMap, sync::Arc};

const SOURCES: &[(Feature, &[u8])] = &[
    (Feature::Village, include_bytes!("icons/village.webp")),
    (
        Feature::Outpost,
        include_bytes!("icons/pillager_outpost.webp"),
    ),
    (Feature::Shipwreck, include_bytes!("icons/shipwreck.webp")),
    (
        Feature::Monument,
        include_bytes!("icons/ocean_monument.webp"),
    ),
    (
        Feature::Mansion,
        include_bytes!("icons/woodland_mansion.webp"),
    ),
    (
        Feature::AncientCity,
        include_bytes!("icons/ancient_city.webp"),
    ),
    (Feature::TrailRuins, include_bytes!("icons/trail_ruin.webp")),
    (
        Feature::TrialChambers,
        include_bytes!("icons/trial_chambers.webp"),
    ),
    (
        Feature::RuinedPortal,
        include_bytes!("icons/ruined_portal.webp"),
    ),
    (Feature::Stronghold, include_bytes!("icons/stronghold.webp")),
    (
        Feature::SlimeChunk,
        include_bytes!("icons/slime_chunks.webp"),
    ),
    (
        Feature::DesertPyramid,
        include_bytes!("icons/desert_pyramid.webp"),
    ),
    (
        Feature::JungleTemple,
        include_bytes!("icons/jungle_temple.webp"),
    ),
    (Feature::SwampHut, include_bytes!("icons/swamp_hut.webp")),
    (Feature::Igloo, include_bytes!("icons/igloo.webp")),
    (Feature::OceanRuin, include_bytes!("icons/ocean_ruin.webp")),
    (
        Feature::BuriedTreasure,
        include_bytes!("icons/buried_treasure.webp"),
    ),
    (Feature::Mineshaft, include_bytes!("icons/mineshaft.webp")),
    (
        Feature::DesertWell,
        include_bytes!("icons/desert_well.webp"),
    ),
    (Feature::Geode, include_bytes!("icons/amethyst_geode.webp")),
    (
        Feature::Fortress,
        include_bytes!("icons/nether_fortress.webp"),
    ),
    (
        Feature::Bastion,
        include_bytes!("icons/bastion_remnant.webp"),
    ),
    (Feature::EndCity, include_bytes!("icons/end_city.webp")),
    (
        Feature::EndGateway,
        include_bytes!("icons/end_gateway.webp"),
    ),
    (
        Feature::AbandonedCamp,
        include_bytes!("icons/abandoned_camp.png"),
    ),
    (
        Feature::NetherFossil,
        include_bytes!("icons/nether_fossil.png"),
    ),
    (Feature::Spawn, include_bytes!("icons/spawn_point.webp")),
];

/// Biome artwork is shown at 22 logical pixels; this keeps it sharp at 2x density.
const BIOME_ART_SIDE: u32 = 48;
/// POI art is normalised to the largest drawn size (42 px) at 2x density.
const POI_SIDE: u32 = 84;
/// Room around the icon for the baked drop shadow, on each side.
const SHADOW_PAD: u32 = 24;
/// How much larger the painted image is than the nominal icon side.
pub(super) const SHADOW_FRAME: f32 = (POI_SIDE + 2 * SHADOW_PAD) as f32 / POI_SIDE as f32;
/// Canvas shadow: 5 px blur (sigma 2.5), 2 px down, black at 48%, scaled to 3x art.
const SHADOW_SIGMA: f32 = 7.5;
const SHADOW_DROP: u32 = 6;
const SHADOW_ALPHA: f32 = 0.48;
/// Completed structures are drawn at this opacity.
const COMPLETED_ALPHA: f32 = 0.48;

struct Art {
    plain: Arc<RenderImage>,
    shadowed: Arc<RenderImage>,
    faded: Arc<RenderImage>,
}

#[derive(Default)]
pub(super) struct Icons {
    poi: HashMap<(Feature, Option<bool>), Art>,
    biomes: HashMap<u8, Arc<RenderImage>>,
}

impl Icons {
    /// Map icons only; biome art loads separately so markers never wait for it.
    pub fn load(&mut self) -> Result<(), image::ImageError> {
        if self.poi.len() == SOURCES.len() + 2 {
            return Ok(());
        }
        for &(kind, bytes) in SOURCES {
            self.poi.insert((kind, None), poi_art(bytes)?);
        }
        let ships = [
            (true, include_bytes!("icons/end_city_ship.webp").as_slice()),
            (
                false,
                include_bytes!("icons/end_city_no_ship.webp").as_slice(),
            ),
        ];
        for (ship, bytes) in ships {
            self.poi
                .insert((Feature::EndCity, Some(ship)), poi_art(bytes)?);
        }
        Ok(())
    }

    pub fn load_biomes() -> Result<HashMap<u8, Arc<RenderImage>>, image::ImageError> {
        super::biomes::BIOMES
            .iter()
            .map(|biome| Ok((biome.id, decode_scaled(biome.art, BIOME_ART_SIDE)?)))
            .collect()
    }

    pub fn is_loaded(&self) -> bool {
        self.poi.len() == SOURCES.len() + 2
    }

    fn art(&self, marker: Marker) -> Option<&Art> {
        let exact = self.poi.get(&(marker.kind, marker.ship));
        exact.or_else(|| self.poi.get(&(marker.kind, None)))
    }

    /// The plain artwork for toolbars and lists.
    pub fn get(&self, marker: Marker) -> Option<Arc<RenderImage>> {
        self.art(marker).map(|art| art.plain.clone())
    }

    /// Map artwork with its drop shadow, faded when the structure is completed.
    pub fn poi(&self, marker: Marker, completed: bool) -> Option<Arc<RenderImage>> {
        let art = self.art(marker)?;
        Some(if completed {
            art.faded.clone()
        } else {
            art.shadowed.clone()
        })
    }

    fn install_biomes(&mut self, loaded: Result<HashMap<u8, Arc<RenderImage>>, image::ImageError>) {
        match loaded {
            Ok(biomes) => self.biomes = biomes,
            Err(error) => tracing::warn!(%error, "Could not decode biome artwork"),
        }
    }

    pub fn biome(&self, id: u8) -> Option<Arc<RenderImage>> {
        self.biomes.get(&id).cloned()
    }
}

pub(super) fn render_image(mut img: RgbaImage) -> Arc<RenderImage> {
    for pixel in img.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(img)]))
}

/// Biome art ships at its display size, so the resize only runs for larger sources.
fn decode_scaled(bytes: &[u8], side: u32) -> image::ImageResult<Arc<RenderImage>> {
    let source = image::load_from_memory(bytes)?;
    if source.width() == side && source.height() == side {
        return Ok(render_image(source.into_rgba8()));
    }
    Ok(render_image(
        source
            .resize(side, side, imageops::FilterType::Lanczos3)
            .into_rgba8(),
    ))
}

/// Composites the icon over a blurred, offset copy of its alpha like a canvas shadow.
fn with_shadow(icon: &RgbaImage) -> RgbaImage {
    let side = icon.width() + 2 * SHADOW_PAD;
    let mut shadow = RgbaImage::new(side, side);
    for (x, y, pixel) in icon.enumerate_pixels() {
        let alpha = (f32::from(pixel.0[3]) * SHADOW_ALPHA) as u8;
        shadow.put_pixel(
            x + SHADOW_PAD,
            y + SHADOW_PAD + SHADOW_DROP,
            Rgba([0, 0, 0, alpha]),
        );
    }
    let mut frame = imageops::blur(&shadow, SHADOW_SIGMA);
    imageops::overlay(
        &mut frame,
        icon,
        i64::from(SHADOW_PAD),
        i64::from(SHADOW_PAD),
    );
    frame
}

/// Plain, shadowed and faded variants of one POI artwork.
fn poi_art(bytes: &[u8]) -> image::ImageResult<Art> {
    let source = image::load_from_memory(bytes)?;
    let fitted = source
        .resize(POI_SIDE, POI_SIDE, imageops::FilterType::Lanczos3)
        .into_rgba8();
    let mut icon = RgbaImage::new(POI_SIDE, POI_SIDE);
    let (left, top) = (
        (POI_SIDE - fitted.width()) / 2,
        (POI_SIDE - fitted.height()) / 2,
    );
    imageops::overlay(&mut icon, &fitted, i64::from(left), i64::from(top));
    let shadowed = with_shadow(&icon);
    let mut faded = shadowed.clone();
    for pixel in faded.pixels_mut() {
        pixel.0[3] = (f32::from(pixel.0[3]) * COMPLETED_ALPHA) as u8;
    }
    Ok(Art {
        plain: render_image(icon),
        shadowed: render_image(shadowed),
        faded: render_image(faded),
    })
}

impl Lab {
    /// Artwork decoding resizes and shadows every icon, so it runs off the UI thread once.
    pub(super) fn load_icons(&mut self, cx: &mut Context<'_, Self>) {
        if self.icons.is_loaded() || self.icons_loading {
            return;
        }
        self.icons_loading = true;
        let job = cx.background_spawn(async move {
            let mut icons = Icons::default();
            icons.load().map(|()| icons)
        });
        let biomes = cx.background_spawn(async move { Icons::load_biomes() });
        cx.spawn(async move |view, cx| {
            let loaded = job.await;
            let update = view.update(cx, |lab, cx| lab.icons_loaded(loaded, cx));
            update.unwrap_or_else(|error| tracing::debug!(%error, "Seed map closed"));
            let biomes = biomes.await;
            let update = view.update(cx, |lab, cx| lab.biomes_loaded(biomes, cx));
            update.unwrap_or_else(|error| tracing::debug!(%error, "Seed map closed"));
        })
        .detach();
    }

    fn biomes_loaded(
        &mut self,
        loaded: Result<HashMap<u8, Arc<RenderImage>>, image::ImageError>,
        cx: &mut Context<'_, Self>,
    ) {
        self.icons.install_biomes(loaded);
        cx.notify();
    }

    fn icons_loaded(
        &mut self,
        loaded: Result<Icons, image::ImageError>,
        cx: &mut Context<'_, Self>,
    ) {
        self.icons_loading = false;
        match loaded {
            Ok(icons) => self.icons = icons,
            Err(error) => self.error = Some(InvalidSlice::Engine(error.to_string())),
        }
        cx.notify();
    }
}
