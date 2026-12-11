// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_storage::DataDir;

use crate::desktop::{
    content::ContentInstance, instance_discovery::discover_roots, instance_model::InstanceRoot,
};

pub(super) fn instances(data: &DataDir) -> Vec<ContentInstance> {
    let locations = match axlauncher_state::locations::load_locations(data) {
        Ok(locations) => locations,
        Err(error) => {
            tracing::debug!(%error, "could not read roots for content maintenance");
            return Vec::new();
        }
    };
    let roots = std::iter::once(InstanceRoot::Workspace).chain(
        locations
            .minecraft_roots()
            .cloned()
            .map(InstanceRoot::Minecraft),
    );
    discover_roots(Some(data), roots)
        .into_iter()
        .flat_map(|(_, discovery)| discovery.instances)
        .filter_map(|instance| instance.content_instance())
        .collect()
}
