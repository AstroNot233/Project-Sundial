// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Renders Markdown and HTML in GPUI with a supplied image transport.

#![forbid(unsafe_code)]

mod blocks;
mod html;
mod image_cache;
mod image_placeholder;
mod image_preview;
mod images;
mod picture;
mod preview;

pub use image_cache::ImageFetchError;
pub use preview::{ContentDocument, ContentImages, ContentRenderer, ContentType};
