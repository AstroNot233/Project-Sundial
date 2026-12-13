use crate::i18n::tr;
use crate::panel::lab::{Lab, Mode, ores::ORE_MAX_SCALE};
use axlauncher_core::desktop::seed_map::Dimension;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{AnyElement, App, Context, DesignIcon, IconName, Label, px};
#[derive(Clone, Copy)]
enum Glyph {
    Pickaxe,
    Spinner,
}

impl Glyph {
    fn icon(self) -> axlauncher_ui::Icon {
        match self {
            Self::Pickaxe => axlauncher_ui::Icon::new(DesignIcon::Pickaxe).size_3(),
            Self::Spinner => axlauncher_ui::Icon::new(IconName::RefreshCw).size_3(),
        }
    }
}

impl Lab {
    /// The chip text and its glyph: a pickaxe for limits, a spinner while scanning, none otherwise.
    fn ore_status_text(&self, cx: &App) -> Option<(Option<Glyph>, String)> {
        if self.mode != Mode::Ores {
            return None;
        }
        if self.camera.scale > ORE_MAX_SCALE {
            return Some((
                Some(Glyph::Pickaxe),
                tr(cx, "seed-map.zoom-to-scan-ores").to_owned(),
            ));
        }
        if self.dimension == Dimension::End {
            return Some((
                Some(Glyph::Pickaxe),
                tr(cx, "seed-map.no-ores-in-end").to_owned(),
            ));
        }
        if self.ores.failed() {
            return Some((None, tr(cx, "seed-map.ore-scan-failed").to_owned()));
        }
        if let Some((processed, total)) = self.ores.progress() {
            let text = tr(cx, "seed-map.scanning-ores")
                .replace("{processed}", &processed.to_string())
                .replace("{total}", &total.to_string());
            return Some((Some(Glyph::Spinner), text));
        }
        if self.tiles.loading() {
            return Some((Some(Glyph::Spinner), tr(cx, "seed-map.loading").to_owned()));
        }
        let key = if self.ores.truncated() {
            "seed-map.ore-truncated"
        } else {
            "seed-map.ore-candidate"
        };
        Some((None, tr(cx, key).to_owned()))
    }

    /// The ore mode's status replaces the loading chip at the top center.
    pub(in crate::panel::lab) fn ore_status(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let (icon, text) = self.ore_status_text(cx)?;
        Some(crate::panel::lab::overlays::top_center(
            self.chip(cx)
                .max_w(px(420.))
                .when_some(icon, |chip, glyph| chip.child(glyph.icon()))
                .child(Label::new(text).id("map-ore-status").text_xs()),
        ))
    }
}
