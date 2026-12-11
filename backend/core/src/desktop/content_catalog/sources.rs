// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::{ProjectKind, Provider, SearchScope};

/// The outcome of a source participating in this search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceStatus {
    Ok,
    Failed(String),
    Skipped(SkipReason),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    MissingApiKey,
}

pub(super) fn sources_for(
    scope: SearchScope,
    kind: ProjectKind,
    instance: bool,
    cf_configured: bool,
) -> impl Iterator<Item = (Provider, SourceStatus)> {
    kind.providers()
        .iter()
        .copied()
        .filter_map(move |provider| {
            if !scope.includes(provider) || (instance && provider == Provider::BbsMc) {
                return None;
            }
            let status = if provider == Provider::CurseForge && !cf_configured {
                SourceStatus::Skipped(SkipReason::MissingApiKey)
            } else {
                SourceStatus::Ok
            };
            Some((provider, status))
        })
}

#[cfg(test)]
#[path = "../../../../../tests/backend/core/src/desktop/content_catalog/sources.rs"]
mod tests;
