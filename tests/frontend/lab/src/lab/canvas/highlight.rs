// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn unselected_biomes_darken_in_the_overworld_and_lighten_elsewhere() {
    let base = RgbaImage::from_pixel(2, 1, Rgba([200, 100, 0, 255]));
    let ids = [185, 1];
    let overworld = Tint::new([185], Dimension::Overworld).unwrap();
    let shaded = overworld.apply(&base, &ids);
    assert_eq!(shaded.get_pixel(0, 0), &Rgba([200, 100, 0, 255]));
    assert_eq!(shaded.get_pixel(1, 0), &Rgba([60, 30, 0, 255]));
    let nether = Tint::new([185], Dimension::Nether)
        .unwrap()
        .apply(&base, &ids);
    assert_eq!(nether.get_pixel(1, 0), &Rgba([245, 225, 205, 255]));
    assert!(Tint::new([], Dimension::End).is_none());
    assert!(overworld.contains(185) && !overworld.contains(1));
}
