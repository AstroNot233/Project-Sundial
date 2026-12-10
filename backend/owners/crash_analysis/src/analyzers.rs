// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use crate::Finding;
use axlauncher_mod_metadata::ModManifest;

pub(crate) fn refine(mods: &[ModManifest], findings: &mut [Finding]) {
    for finding in findings {
        let lines = finding
            .evidence
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>();
        let text = <[_]>::join(&lines, "\n");
        finding.mods = mods
            .iter()
            .filter(|manifest| {
                manifest
                    .mixin_configs
                    .iter()
                    .any(|config| !config.is_empty() && text.contains(config))
                    || text.contains(&format!("'{}'", manifest.id))
                    || (is_dependency_finding(finding.id)
                        && text.contains(&format!("({})", manifest.id)))
            })
            .map(|manifest| manifest.id.clone())
            .take(12)
            .collect();
        if !is_dependency_finding(finding.id) {
            continue;
        }
        let dependencies = text
            .lines()
            .filter(|line| {
                line.contains("requires")
                    || line.contains("Mod ID:")
                    || line.contains("Requested by")
                    || line.contains("depends")
            })
            .take(12)
            .collect::<Vec<_>>();
        if !dependencies.is_empty() {
            finding
                .captures
                .push(("dependencies".to_owned(), <[_]>::join(&dependencies, "\n")));
        }
    }
}

fn is_dependency_finding(id: &str) -> bool {
    matches!(
        id,
        "fabric-dependencies" | "forge-dependencies" | "incompatible-mods" | "duplicate-mods"
    )
}
