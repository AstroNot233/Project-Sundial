use std::collections::{BTreeMap, BTreeSet};

use axlauncher_network_spi::auth::{AuthNetwork, Body};
use serde::Deserialize;

use super::{Catalog, CatalogError, File, MINECRAFT_GAME_ID, endpoint};

// Each match can carry several records, including candidate files we do not use.
const BATCH_LIMIT: usize = 50;

/// Exact file matches keyed by the requested CurseForge fingerprint.
/// A fingerprint can identify several files, so callers can verify their digests.
pub type FingerprintMatches = BTreeMap<u32, Vec<File>>;

impl<N: AuthNetwork> Catalog<N> {
    /// Queries precomputed CurseForge fingerprints and omits those without an exact match.
    pub async fn match_fingerprints(
        &self,
        fingerprints: &[u32],
    ) -> Result<FingerprintMatches, CatalogError> {
        let unique = fingerprints.iter().copied().collect::<BTreeSet<_>>();
        let fingerprints: Vec<_> = unique.into_iter().collect();
        let url = endpoint(&format!("/fingerprints/{MINECRAFT_GAME_ID}"));
        let mut matches = BTreeMap::new();
        for chunk in fingerprints.chunks(BATCH_LIMIT) {
            let body = Body::Json(serde_json::json!({ "fingerprints": chunk }).to_string());
            let result: MatchResult = self.data(url.clone(), Some(body)).await?;
            merge_matches(&mut matches, chunk, result)?;
        }
        Ok(matches)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MatchResult {
    is_cache_built: bool,
    exact_matches: Vec<ExactMatch>,
}

#[derive(Deserialize)]
struct ExactMatch {
    id: u32,
    file: File,
}

fn merge_matches(
    matches: &mut FingerprintMatches,
    requested: &[u32],
    result: MatchResult,
) -> Result<(), CatalogError> {
    if !result.is_cache_built {
        return Err(CatalogError::FingerprintIndexUnavailable);
    }
    for ExactMatch { id, file } in result.exact_matches {
        // CurseForge can return candidates from outside the requested game or batch.
        if file.game_id != MINECRAFT_GAME_ID {
            continue;
        }
        let fingerprint = file.file_fingerprint.ok_or(CatalogError::InvalidResponse)?;
        if requested.binary_search(&fingerprint).is_err() {
            continue;
        }
        if file.mod_id != id || file.id == 0 || id == 0 {
            return Err(CatalogError::InvalidResponse);
        }
        matches.entry(fingerprint).or_default().push(file);
    }
    Ok(())
}
