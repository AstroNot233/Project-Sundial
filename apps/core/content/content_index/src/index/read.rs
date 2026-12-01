// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension, Row, params, types::Type};

use crate::{Channel, Platform, ProjectRef, Sha1, Target, VersionRef};

use super::{
    Dependency, DependencyKind, Description, Freshen, IndexError, IndexSession, ProjectRecord,
    VersionRecord,
};

impl IndexSession<'_> {
    pub fn cached_projects(&self, hashes: &[Sha1]) -> Result<Vec<ProjectRecord>, IndexError> {
        let mut seen = BTreeSet::new();
        Ok(self
            .describe(hashes, None)?
            .into_iter()
            .filter_map(|entry| entry.project)
            .filter(|project| seen.insert(project.reference.clone()))
            .collect())
    }

    pub fn project_targets(&self, project: &ProjectRef) -> Result<Vec<Target>, IndexError> {
        let connection = &self.connection;
        let mut query =
            connection.prepare_cached("SELECT target FROM update_check WHERE project_ref = ?1")?;
        let keys = query
            .query_map([project.as_str()], |row| row.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(keys.iter().filter_map(|key| Target::stored(key)).collect())
    }

    pub fn project_match(&self, project: &ProjectRef) -> Result<Option<Sha1>, IndexError> {
        let connection = &self.connection;
        let hash: Option<String> = connection
            .prepare_cached(
                "SELECT lookup.sha1 FROM file_lookup lookup
            JOIN version ON version.version_ref = lookup.version_ref
            WHERE version.project_ref = ?1 ORDER BY version.published_at DESC, lookup.sha1 LIMIT 1",
            )?
            .query_row([project.as_str()], |row| row.get(0))
            .optional()?;
        Ok(hash.and_then(|hash| hash.parse().ok()))
    }

    pub fn lookup_misses(
        &self,
        hashes: &[Sha1],
        platform: Platform,
    ) -> Result<Vec<Sha1>, IndexError> {
        let connection = &self.connection;
        let now = self.now();
        let mut misses = Vec::new();
        for hash in hashes {
            let row = lookup(connection, hash, platform)?;
            misses.extend(
                row.filter(|row| lookup_missed(row, now))
                    .map(|_| hash.clone()),
            );
        }
        Ok(misses)
    }

    pub fn lookup_needs(
        &self,
        hashes: &[Sha1],
        platform: Platform,
        mode: Freshen,
    ) -> Result<Vec<Sha1>, IndexError> {
        let connection = &self.connection;
        let now = self.now();
        hashes
            .iter()
            .filter_map(|hash| {
                let found = lookup(connection, hash, platform);
                match found {
                    Ok(row) if lookup_fresh(row.as_ref(), mode, now) => None,
                    Ok(_) => Some(Ok(hash.clone())),
                    Err(error) => Some(Err(error.into())),
                }
            })
            .collect()
    }

    pub fn stale_projects(
        &self,
        projects: &[ProjectRef],
        mode: Freshen,
    ) -> Result<BTreeSet<ProjectRef>, IndexError> {
        if mode == Freshen::All {
            return Ok(projects.iter().cloned().collect());
        }
        let mut query = self
            .connection
            .prepare_cached("SELECT expires_at FROM project WHERE project_ref = ?1")?;
        let now = self.now();
        let mut stale = BTreeSet::new();
        for key in projects {
            let expires: Option<i64> = query
                .query_row([key.as_str()], |row| row.get(0))
                .optional()?;
            stale.extend(
                expires
                    .is_none_or(|expiry| expiry <= now)
                    .then(|| key.clone()),
            );
        }
        Ok(stale)
    }

    pub fn stale_updates(
        &self,
        pairs: &[(ProjectRef, Target)],
        mode: Freshen,
    ) -> Result<BTreeSet<(ProjectRef, Target)>, IndexError> {
        if mode == Freshen::All {
            return Ok(pairs.iter().cloned().collect());
        }
        let mut query = self.connection.prepare_cached(
            "SELECT expires_at FROM update_check WHERE project_ref = ?1 AND target = ?2",
        )?;
        let now = self.now();
        let mut stale = BTreeSet::new();
        for (project, target) in pairs {
            let expires: Option<i64> = query
                .query_row(params![project.as_str(), target.key()], |row| row.get(0))
                .optional()?;
            stale.extend(
                expires
                    .is_none_or(|expiry| expiry <= now)
                    .then(|| (project.clone(), target.clone())),
            );
        }
        Ok(stale)
    }

    pub fn fingerprint(&self, sha1: &Sha1) -> Result<Option<u32>, IndexError> {
        let connection = &self.connection;
        let value = connection
            .prepare_cached("SELECT fingerprint FROM file WHERE sha1 = ?1")?
            .query_row([sha1.as_str()], |row| row.get(0))
            .optional()?;
        Ok(value.flatten())
    }

    pub fn describe(
        &self,
        hashes: &[Sha1],
        target: Option<&Target>,
    ) -> Result<Vec<Description>, IndexError> {
        let snapshot = self.connection.unchecked_transaction()?;
        let now = self.now();
        let descriptions = hashes
            .iter()
            .map(|hash| describe(&snapshot, hash, target, now))
            .collect::<Result<Vec<_>, _>>()?;
        snapshot.commit()?;
        Ok(descriptions)
    }
}

fn describe(
    connection: &Connection,
    sha1: &Sha1,
    target: Option<&Target>,
    now: i64,
) -> Result<Description, IndexError> {
    let modrinth = lookup(connection, sha1, Platform::Modrinth)?;
    let mut description = Description::default();
    let installed = match modrinth {
        Some((Some(reference), _)) => (Platform::Modrinth, reference),
        other => match lookup(connection, sha1, Platform::CurseForge)? {
            Some((Some(reference), _)) => (Platform::CurseForge, reference),
            Some((None, curseforge_expires)) => {
                description.unmatched = other.as_ref().is_some_and(|row| lookup_missed(row, now))
                    && curseforge_expires.is_some_and(|value| value > now);
                return Ok(description);
            }
            None => return Ok(description),
        },
    };
    let Some(version) = version(connection, Some(&installed.1))? else {
        return Ok(description);
    };
    description.platform = Some(installed.0);
    if let Some((project, expires)) = project(connection, &version.project)? {
        description.latest = self::version(connection, project.latest.as_ref())?;
        description.project_stale = expires <= now;
        description.project = Some(project);
    }
    if let Some(target) = target {
        describe_update(connection, sha1, &version, target, now, &mut description)?;
    }
    description.installed = Some(version);
    Ok(description)
}

fn describe_update(
    connection: &Connection,
    sha1: &Sha1,
    installed: &VersionRecord,
    target: &Target,
    now: i64,
    description: &mut Description,
) -> Result<(), IndexError> {
    let target = target.for_installed(installed.channel);
    let Some((reference, expires)) = update(connection, &installed.project, &target)? else {
        return Ok(());
    };
    description.update_checked = true;
    description.update_stale = expires <= now;
    description.update = version(connection, reference.as_ref())?.filter(|candidate| {
        candidate.project == installed.project
            && candidate.reference != installed.reference
            && candidate.published_at > installed.published_at
            && candidate
                .primary_sha1
                .as_ref()
                .is_some_and(|hash| hash != sha1)
    });
    Ok(())
}

type LookupRow = (Option<VersionRef>, Option<i64>);

fn lookup_missed(row: &LookupRow, now: i64) -> bool {
    matches!(row, (None, Some(expires)) if *expires > now)
}

fn lookup_fresh(row: Option<&LookupRow>, mode: Freshen, now: i64) -> bool {
    row.is_some_and(|(_, expires)| {
        expires.is_none_or(|expires| mode == Freshen::Expired && expires > now)
    })
}

fn lookup(
    connection: &Connection,
    sha1: &Sha1,
    platform: Platform,
) -> rusqlite::Result<Option<LookupRow>> {
    connection
        .prepare_cached(
            "SELECT version_ref, expires_at FROM file_lookup WHERE sha1 = ?1 AND platform = ?2",
        )?
        .query_row(params![sha1.as_str(), platform.as_str()], |row| {
            Ok((version_ref(row, 0)?, row.get(1)?))
        })
        .optional()
}

fn version_ref(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<VersionRef>> {
    Ok(row
        .get::<_, Option<String>>(column)?
        .map(VersionRef::stored))
}

fn update(
    connection: &Connection,
    reference: &ProjectRef,
    target: &Target,
) -> rusqlite::Result<Option<(Option<VersionRef>, i64)>> {
    connection.prepare_cached("SELECT latest_version_ref, expires_at FROM update_check WHERE project_ref = ?1 AND target = ?2")?
        .query_row(params![reference.as_str(), target.key()], |row| Ok((version_ref(row, 0)?, row.get(1)?))).optional()
}

fn project(
    connection: &Connection,
    reference: &ProjectRef,
) -> rusqlite::Result<Option<(ProjectRecord, i64)>> {
    connection.prepare_cached("SELECT slug, name, authors, icon_url, latest_version_ref, expires_at FROM project WHERE project_ref = ?1")?
        .query_row([reference.as_str()], |row| Ok((ProjectRecord {
            reference: reference.clone(), slug: row.get(0)?, name: row.get(1)?, authors: strings(row, 2)?,
            icon_url: row.get(3)?, latest: version_ref(row, 4)?,
        }, row.get(5)?))).optional()
}

fn version(
    connection: &Connection,
    reference: Option<&VersionRef>,
) -> rusqlite::Result<Option<VersionRecord>> {
    let Some(reference) = reference else {
        return Ok(None);
    };
    let mut version = connection.prepare_cached("SELECT project_ref, label, channel, published_at, primary_sha1, file_name, loaders, game_versions FROM version WHERE version_ref = ?1")?
        .query_row([reference.as_str()], |row| read_version(row, reference)).optional()?;
    if let Some(version) = &mut version {
        version.dependencies = dependencies(connection, reference)?;
    }
    Ok(version)
}

fn dependencies(
    connection: &Connection,
    version: &VersionRef,
) -> rusqlite::Result<Vec<Dependency>> {
    let mut query = connection.prepare_cached(
        "SELECT project_ref, kind FROM version_dependency WHERE version_ref = ?1 ORDER BY rowid",
    )?;
    query
        .query_map([version.as_str()], |row| {
            let project = row.get::<_, Option<String>>(0)?.map(ProjectRef::stored);
            let kind = DependencyKind::stored(row.get(1)?).ok_or(rusqlite::Error::InvalidQuery)?;
            Ok(Dependency { project, kind })
        })?
        .collect()
}

fn read_version(row: &Row<'_>, reference: &VersionRef) -> rusqlite::Result<VersionRecord> {
    let channel = row.get::<_, String>(2)?;
    let channel = Channel::stored(&channel).ok_or(rusqlite::Error::InvalidQuery)?;
    let sha1 = row
        .get::<_, Option<String>>(4)?
        .map(|hash| hash.parse())
        .transpose()
        .map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(4, Type::Text, Box::new(error))
        })?;
    Ok(VersionRecord {
        reference: reference.clone(),
        project: ProjectRef::stored(row.get(0)?),
        label: row.get(1)?,
        channel,
        published_at: row.get(3)?,
        primary_sha1: sha1,
        file_name: row.get(5)?,
        loaders: strings(row, 6)?,
        game_versions: strings(row, 7)?,
        dependencies: Vec::new(),
    })
}

fn strings(row: &Row<'_>, column: usize) -> rusqlite::Result<Vec<String>> {
    let value = row.get::<_, String>(column)?;
    serde_json::from_str(&value).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
    })
}
