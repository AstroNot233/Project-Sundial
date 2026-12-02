// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use rusqlite::Connection;

use crate::{IndexError, IndexSession, Sha1, Target, UpdateKey, UpgradeVersions};

use super::{provider_lookups, update, version};

impl IndexSession<'_> {
    /// Uses the batched catalog result for each hash regardless of release date.
    pub fn upgrade_versions(
        &self,
        hashes: &[Sha1],
        target: &Target,
    ) -> Result<Vec<UpgradeVersions>, IndexError> {
        let snapshot = self.connection.unchecked_transaction()?;
        let versions = hashes
            .iter()
            .map(|hash| upgrade_versions(&snapshot, hash, target))
            .collect::<Result<Vec<_>, _>>()?;
        snapshot.commit()?;
        Ok(versions)
    }
}

fn upgrade_versions(
    connection: &Connection,
    hash: &Sha1,
    target: &Target,
) -> Result<UpgradeVersions, IndexError> {
    let lookups = provider_lookups(connection, hash)?;
    let reference = lookups.preferred().map(|(_, reference)| reference);
    let Some(installed) = version(connection, reference)? else {
        return Ok(UpgradeVersions::default());
    };
    let key = UpdateKey::new(
        installed.project.clone(),
        target.for_installed(installed.channel),
        hash,
    );
    let result = update(connection, &key)?;
    let candidate = version(
        connection,
        result
            .as_ref()
            .and_then(|(reference, _)| reference.as_ref()),
    )?
    .filter(|version| version.project == installed.project);
    Ok(UpgradeVersions {
        installed: Some(installed),
        candidate,
        checked: result.is_some(),
    })
}
