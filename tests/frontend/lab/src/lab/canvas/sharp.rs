// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn magnified_texels_use_power_of_two_copies_up_to_eight() {
    assert_eq!(factor(1.), 1);
    assert_eq!(factor(1.4), 1);
    assert_eq!(factor(2.), 2);
    assert_eq!(factor(5.), 4);
    assert_eq!(factor(16.), 8);
}

#[test]
fn magnified_copies_repeat_each_texel_without_blending() {
    let pixels = RgbaImage::from_fn(2, 2, |x, y| {
        image::Rgba([x as u8 * 200, y as u8 * 200, 0, 255])
    });
    let large = image::imageops::resize(&pixels, 8, 8, FilterType::Nearest);
    assert_eq!(large.get_pixel(3, 3), pixels.get_pixel(0, 0));
    assert_eq!(large.get_pixel(4, 0), pixels.get_pixel(1, 0));
}
