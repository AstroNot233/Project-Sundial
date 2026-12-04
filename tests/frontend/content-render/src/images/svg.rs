// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use image::Limits;
use resvg::usvg::fontdb::{Database, Family, Weight};
use resvg::usvg::layout::PositionedGlyph;
use resvg::usvg::{self, Node, Tree};

use super::{rasterize, render_options};

const STATUS_BADGE: &str = include_str!("../../fixtures/status-badge.svg");
const RELEASE_BADGE: &str = include_str!("../../fixtures/release-badge.svg");
// Synthetic Latin and symbol faces make these tests independent of host fonts.
const BADGE_FONTS: &[u8] = include_bytes!("../../fixtures/badge-test-fonts.ttc");
const TEST_SANS: &str = "Axolotl Test Sans";
const TEST_SYMBOLS: &str = "Axolotl Test Symbols";
const FALLBACK_SANS: &str = "Liberation Sans";

#[test]
fn svg_badge_honors_text_anchor_and_length() {
    let tree = Tree::from_str(STATUS_BADGE, &fixture_options()).unwrap();
    let mut remaining = 96 * 20 * 4;
    let frame = rasterize(&tree, &Limits::default(), &mut remaining).unwrap();
    let pixels = frame.buffer();
    assert_eq!(pixels.dimensions(), (96, 20));
    assert_eq!(remaining, 0);
    assert_eq!(pixels.get_pixel(0, 0).0, [85, 85, 85, 255]);
    assert_eq!(pixels.get_pixel(42, 0).0, [17, 204, 68, 255]);

    for (left, right, text_length) in [(0, 42, 27), (42, 96, 38)] {
        let columns: Vec<_> = pixels
            .enumerate_pixels()
            .filter(|(x, _, pixel)| {
                (left..right).contains(x) && pixel.0[..3].iter().all(|&c| c > 220)
            })
            .inspect(|(_, y, _)| {
                assert!((5..14).contains(y), "badge text outside its baseline");
            })
            .map(|(x, _, _)| x)
            .collect();
        let start = *columns.iter().min().expect("badge text should be visible");
        let end = *columns.iter().max().unwrap();
        assert!((text_length - 4..=text_length).contains(&(end - start + 1)));
        assert!((start + end + 1).abs_diff(left + right) <= 2);
    }
}

#[test]
fn svg_badge_shapes_ligatures_and_falls_back_for_missing_glyphs() {
    let options = fixture_options();
    assert_eq!(
        options.fontdb.family_name(&Family::SansSerif),
        FALLBACK_SANS
    );
    let tree = Tree::from_str(RELEASE_BADGE, &options).unwrap();
    let label = glyphs(&tree, "label");
    let shaped: Vec<_> = label.iter().map(|glyph| glyph.text.as_str()).collect();
    assert_eq!(shaped, ["v", "e", "r", "i", "fi", "e", "d"]);
    for glyph in label {
        assert_face(&tree, glyph, TEST_SANS, Weight::NORMAL);
    }

    let version = glyphs(&tree, "version");
    let [letter, digit, symbol] = version.as_slice() else {
        panic!("expected a letter, a digit and a check mark");
    };
    assert_face(&tree, letter, FALLBACK_SANS, Weight::BOLD);
    assert_face(&tree, digit, FALLBACK_SANS, Weight::BOLD);
    assert_eq!(symbol.text, "✓");
    assert_face(&tree, symbol, TEST_SYMBOLS, Weight::NORMAL);
    assert!(digit.transform().tx < symbol.transform().tx);

    let mut remaining = 110 * 20 * 4;
    let frame = rasterize(&tree, &Limits::default(), &mut remaining).unwrap();
    assert!(frame.buffer().enumerate_pixels().any(|(x, _, pixel)| {
        x as f32 >= symbol.transform().tx && pixel.0[..3].iter().all(|&c| c > 220)
    }));
}

fn fixture_options() -> usvg::Options<'static> {
    let mut fonts = Database::new();
    fonts.load_font_data(BADGE_FONTS.to_vec());
    // Model a host with a missing generic alias but an installed fallback family.
    let sans_faces: Vec<_> = fonts
        .faces()
        .filter(|face| face.families[0].0 == TEST_SANS)
        .cloned()
        .collect();
    assert_eq!(sans_faces.len(), 2);
    for mut face in sans_faces {
        face.families[0].0 = FALLBACK_SANS.to_owned();
        fonts.push_face_info(face);
    }
    render_options(fonts)
}

fn glyphs<'a>(tree: &'a Tree, id: &str) -> Vec<&'a PositionedGlyph> {
    let Some(Node::Text(text)) = tree.node_by_id(id) else {
        panic!("missing text node {id}");
    };
    text.layouted()
        .iter()
        .flat_map(|span| &span.positioned_glyphs)
        .collect()
}

fn assert_face(tree: &Tree, glyph: &PositionedGlyph, family: &str, weight: Weight) {
    let face = tree.fontdb().face(glyph.font).unwrap();
    assert_eq!(face.families[0].0, family, "glyph {}", glyph.text);
    assert_eq!(face.weight, weight, "glyph {}", glyph.text);
    assert_ne!(glyph.id.0, 0, "missing glyph {}", glyph.text);
}
