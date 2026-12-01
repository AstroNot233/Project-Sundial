// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axlauncher_content_index::{Platform, ProjectRef};
use axlauncher_storage::DataDir;

use super::*;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nmock";

struct Icons<'a>(&'a AtomicUsize);

impl IconSource for Icons<'_> {
    async fn icon(&self, url: &str) -> Result<Vec<u8>, IconError> {
        let request = Rc::new(url);
        tokio::task::yield_now().await;
        self.0.fetch_add(1, Ordering::Relaxed);
        match *request {
            "https://example.invalid/refused" => Err(IconError::Refused),
            "https://example.invalid/unavailable" => Err(IconError::Unavailable),
            _ => Ok(PNG.to_vec()),
        }
    }
}

#[tokio::test]
async fn borrowed_icon_requests_cache_images_and_permanent_refusals() {
    let root = tempfile::tempdir().unwrap();
    let index = ContentIndex::new(&DataDir::isolated(root.path()).unwrap());
    let projects: Vec<_> = ["found", "refused", "unavailable", "four", "five"]
        .into_iter()
        .map(|id| ProjectRecord {
            reference: ProjectRef::new(Platform::Modrinth, id),
            slug: id.into(),
            name: id.into(),
            authors: vec![],
            icon_url: Some(format!("https://example.invalid/{id}")),
            latest: None,
        })
        .collect();
    let requests = AtomicUsize::new(0);
    let stop = CancellationToken::new();
    refresh(&index, &Icons(&requests), &projects, &stop).await;
    assert_eq!(requests.into_inner(), projects.len());
    for (project, retry) in projects.iter().zip([false, false, true, false, false]) {
        let url = project.icon_url.as_deref().unwrap();
        assert_eq!(index.icon_needs(&project.reference, url).unwrap(), retry);
    }
    let image = index.project_icon(&projects[0].reference).unwrap().unwrap();
    assert_eq!(std::fs::read(image).unwrap(), PNG);
    assert!(
        index
            .project_icon(&projects[1].reference)
            .unwrap()
            .is_none()
    );
}
