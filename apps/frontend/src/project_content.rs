// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_render::{ContentRenderer, ImageFetchError};
use axlauncher_core::desktop::content_catalog::project_images::project_image;

pub(crate) fn renderer() -> ContentRenderer {
    ContentRenderer::new(fetch_image)
}

async fn fetch_image(url: String) -> Result<Vec<u8>, ImageFetchError> {
    project_image(url).await.map_err(|error| {
        let detail = error.to_string();
        match error.retry_delay() {
            Some(delay) => ImageFetchError::retryable(detail, delay),
            None => ImageFetchError::permanent(detail),
        }
    })
}
