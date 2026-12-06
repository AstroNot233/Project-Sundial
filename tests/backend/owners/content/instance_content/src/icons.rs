// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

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
        .map(|id| {
            (
                ProjectRef::new(Platform::Modrinth, id),
                format!("https://example.invalid/{id}"),
            )
        })
        .collect();
    let requests = AtomicUsize::new(0);
    let stop = CancellationToken::new();
    refresh(&index, &Icons(&requests), &projects, &stop).await;
    assert_eq!(requests.into_inner(), projects.len());
    let session = index.session().unwrap();
    assert_eq!(
        session.icon_needs(&projects).unwrap(),
        [projects[2].0.clone()].into()
    );
    let keys: Vec<_> = projects
        .iter()
        .map(|(project, _)| project.clone())
        .collect();
    let paths = session.project_icons(&keys).unwrap();
    assert_eq!(std::fs::read(&paths[&keys[0]]).unwrap(), PNG);
    assert!(!paths.contains_key(&keys[1]));
    assert_eq!(paths.len(), 3);
}
