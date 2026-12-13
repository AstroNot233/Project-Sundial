use super::{Lab, Pick};
use axlauncher_core::desktop::seed_map::Marker;
use axlauncher_ui::{
    Bounds, Hsla, PathBuilder, Pixels, Point, Window, fill, outline, point, px, rgb, rgba, size,
};
const COMPLETED_FILL: u32 = 0x1BD96A;
/// The original map enlarges POI icons by half when closer than 4 blocks per pixel.
pub(super) fn icon_scale(scale: f64) -> f32 {
    if scale < 4. { 1.5 } else { 1. }
}

impl Lab {
    /// Markers of the current level whose tiles touch the view, in stable tile order.
    pub(super) fn markers(&self) -> Vec<Marker> {
        let level = self.camera.level();
        let mut regions = self
            .tiles
            .iter()
            .filter(|(key, _)| key.scale == level && !key.preview)
            .filter(|(key, _)| {
                self.camera
                    .tile_bounds(**key)
                    .intersects(&self.camera.bounds)
            })
            .collect::<Vec<_>>();
        regions.sort_unstable_by_key(|(key, _)| (key.x, key.z));
        let padded = self.camera.bounds.dilate(axlauncher_ui::px(28.));
        regions
            .into_iter()
            .flat_map(|(_, tile)| tile.markers.iter().copied())
            .filter(|marker| padded.contains(&self.camera.screen(marker.at)))
            .collect()
    }

    pub(super) fn selected_marker(&self) -> Option<Marker> {
        match self.pick {
            Pick::Feature(marker) => Some(marker),
            _ => None,
        }
    }
}
pub(super) fn disc(
    window: &mut Window,
    center: Point<Pixels>,
    radius: f32,
    color: impl Into<Hsla>,
) {
    let rect = Bounds::centered_at(center, size(px(radius * 2.), px(radius * 2.)));
    window.paint_quad(fill(rect, color.into()).corner_radii(px(radius)));
}

pub(super) fn ring(window: &mut Window, center: Point<Pixels>, radius: f32) {
    let rect = Bounds::centered_at(center, size(px(radius * 2.), px(radius * 2.)));
    window.paint_quad(
        outline(rect, rgb(0xFFFFFF), axlauncher_ui::BorderStyle::default())
            .corner_radii(px(radius))
            .border_widths(px(2.)),
    );
}

/// The visited badge: a green disc with a dark rim and a white check.
pub(super) fn completion_badge(window: &mut Window, center: Point<Pixels>) {
    disc(window, center, 8., rgba(0x0F1214E6));
    disc(window, center, 7., rgb(COMPLETED_FILL));
    let mut path = PathBuilder::stroke(px(1.75));
    path.move_to(center + point(px(-3.), px(0.)));
    path.line_to(center + point(px(-0.5), px(2.5)));
    path.line_to(center + point(px(3.5), px(-2.5)));
    if let Ok(check) = path.build() {
        window.paint_path(check, rgb(0xFFFFFF));
    }
}
