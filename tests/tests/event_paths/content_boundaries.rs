// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

pub(super) fn instance_content_edge(owner: &str, dependency: &str) -> bool {
    if owner == "axlauncher_content_names" {
        return matches!(dependency, "axlauncher_domain" | "axlauncher_storage");
    }
    if owner == "axlauncher_content_index" {
        return matches!(
            dependency,
            "axlauncher_storage" | "axlauncher_mod_metadata" | "axlauncher_domain"
        );
    }
    matches!(
        dependency,
        "axlauncher_content_index"
            | "axlauncher_content_names"
            | "axlauncher_download_spi"
            | "axlauncher_spi"
            | "axlauncher_domain"
    )
}
