// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::Target;
use axlauncher_domain::content::{Platform, ProjectRef};

const QUILT_PAIRS: [(Platform, &str, &str); 4] = [
    (Platform::Modrinth, "P7dR8mSH", "qvIfYCYJ"),
    (Platform::CurseForge, "306612", "634179"),
    (Platform::Modrinth, "Ha28R6CL", "lwVhp9o5"),
    (Platform::CurseForge, "308769", "720410"),
];

pub(super) fn counterpart(target: &Target, project: &ProjectRef) -> Option<ProjectRef> {
    if !target.loaders().iter().any(|loader| loader == "quilt") {
        return None;
    }
    let platform = project.platform()?;
    let id = project.id();
    QUILT_PAIRS.iter().find_map(
        |&(provider, fabric, quilt)| match (provider == platform, id) {
            (true, value) if value == fabric => Some(ProjectRef::new(platform, quilt)),
            (true, value) if value == quilt => Some(ProjectRef::new(platform, fabric)),
            _ => None,
        },
    )
}
