// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::Target;
use axlauncher_domain::content::ProjectRef;

use super::substitutes;

/// Project identity is exact until cross-platform equivalences are available.
pub(super) fn matches(target: &Target, requested: &ProjectRef, candidate: &ProjectRef) -> bool {
    requested == candidate
        || substitutes::counterpart(target, requested).as_ref() == Some(candidate)
}
