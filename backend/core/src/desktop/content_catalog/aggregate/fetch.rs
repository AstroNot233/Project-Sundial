// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_spi::modrinth::HashAlgorithm;

use super::super::{bbsmc, curseforge, modrinth, modrinth_service::DesktopModrinth};
use super::{
    Cursor, HashMatches, ProjectSummary, Provider, SearchRequest, SourceFetch, SourceWindow,
};

pub(super) struct Catalogs {
    pub has_data_root: bool,
}

impl SourceFetch for Catalogs {
    async fn search(
        &self,
        cursor: Cursor,
        term: &str,
        request: &SearchRequest,
    ) -> Result<SourceWindow, String> {
        let term = term.to_owned();
        let target = request.target.as_ref();
        match cursor {
            Cursor::Modrinth(offset) if self.has_data_root => {
                modrinth::search_window(term, request.kind, target, request.order, offset)
                    .await
                    .map_err(|error| error.to_string())
            }
            Cursor::Modrinth(_) => {
                Err("Set a launcher data directory before querying Modrinth.".into())
            }
            Cursor::CurseForge(page) => {
                curseforge::search_window(term, request.kind, target, request.order, page)
                    .await
                    .map_err(|error| error.to_string())
            }
            Cursor::BbsMc(offset) => bbsmc::search_window(term, request.order, offset).await,
        }
    }

    async fn hash_matches(&self, hashes: &[String]) -> Result<HashMatches, String> {
        DesktopModrinth
            .versions_by_hash_batched(HashAlgorithm::Sha1, hashes)
            .await
            .map(|matches| {
                matches
                    .into_iter()
                    .map(|(hash, version)| (hash.to_ascii_lowercase(), version.project_id))
                    .collect()
            })
            .map_err(|error| error.to_string())
    }

    async fn local(
        &self,
        provider: Provider,
        ids: Vec<String>,
        request: &SearchRequest,
    ) -> Result<Vec<ProjectSummary>, String> {
        let target = request.target.as_ref();
        match provider {
            Provider::Modrinth => modrinth::local_projects(ids, request.kind, target)
                .await
                .map_err(|error| error.to_string()),
            Provider::CurseForge => curseforge::local_projects(ids, request.kind, target)
                .await
                .map_err(|error| error.to_string()),
            Provider::BbsMc => Ok(Vec::new()),
        }
    }
}
