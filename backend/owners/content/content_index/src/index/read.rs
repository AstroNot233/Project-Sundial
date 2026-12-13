// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{Platform, ProjectRef, VersionRef};
use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension, Row, params, types::Type};

use crate::{Channel, Sha1, Target};

use super::{
    CatalogMatch, Dependency, DependencyKind, Description, Freshen, IndexError, IndexSession,
    InstalledMatch, ProjectRecord, ProviderMatches, UpdateKey, VersionRecord,
};

mod upgrade;
use super::columns::{project_ref, reference, version_ref};

impl IndexSession<'_> {
    /// The preferred cached version for each input hash, in input order.
    pub fn installed_matches(
        &self,
        hashes: &[Sha1],
    ) -> Result<Vec<Option<InstalledMatch>>, IndexError> {
        let snapshot = self.connection.unchecked_transaction()?;
        let matches = installed_matches(&snapshot, hashes)?;
        snapshot.commit()?;
        Ok(matches)
    }

    /// Each provider's cached version for each input hash, in input order.
    pub fn provider_matches(&self, hashes: &[Sha1]) -> Result<Vec<ProviderMatches>, IndexError> {
        let snapshot = self.connection.unchecked_transaction()?;
        let matches = hashes
            .iter()
            .map(|hash| provider_matches(&snapshot, hash))
            .collect::<rusqlite::Result<_>>()?;
        snapshot.commit()?;
        Ok(matches)
    }

    /// The distinct cached projects with an icon URL for the supplied hashes.
    pub fn icon_sources(&self, hashes: &[Sha1]) -> Result<Vec<(ProjectRef, String)>, IndexError> {
        let snapshot = self.connection.unchecked_transaction()?;
        let sources = icon_sources(&snapshot, hashes)?;
        snapshot.commit()?;
        Ok(sources)
    }

    pub fn project_updates(&self, project: &ProjectRef) -> Result<Vec<UpdateKey>, IndexError> {
        let mut query = self.connection.prepare_cached(
            "SELECT target, installed_sha1 FROM update_check WHERE project_ref = ?1",
        )?;
        let keys = query
            .query_map([project.as_str()], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(keys
            .into_iter()
            .filter_map(|(target, hash)| stored_update_key(project, &target, &hash))
            .collect())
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
        keys: &[UpdateKey],
        mode: Freshen,
    ) -> Result<BTreeSet<UpdateKey>, IndexError> {
        if mode == Freshen::All {
            return Ok(keys.iter().cloned().collect());
        }
        let mut query = self.connection.prepare_cached(
            "SELECT expires_at FROM update_check WHERE project_ref = ?1 AND target = ?2 AND installed_sha1 = ?3",
        )?;
        let now = self.now();
        let mut stale = BTreeSet::new();
        for key in keys {
            let expires: Option<i64> = query
                .query_row(
                    params![key.project.as_str(), key.target.key(), key.hash_key()],
                    |row| row.get(0),
                )
                .optional()?;
            stale.extend(
                expires
                    .is_none_or(|expiry| expiry <= now)
                    .then(|| key.clone()),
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

fn installed_matches(
    connection: &Connection,
    hashes: &[Sha1],
) -> rusqlite::Result<Vec<Option<InstalledMatch>>> {
    let mut query = connection.prepare_cached(
        "SELECT project_ref, channel, file_name FROM version WHERE version_ref = ?1",
    )?;
    hashes
        .iter()
        .map(|hash| {
            let identities = provider_lookups(connection, hash)?;
            let Some((platform, reference)) = identities.preferred() else {
                return Ok(None);
            };
            query
                .query_row([reference.as_str()], |row| {
                    let channel: String = row.get(1)?;
                    Ok(InstalledMatch {
                        platform,
                        reference: reference.clone(),
                        project: project_ref(row, 0)?,
                        channel: Channel::stored(&channel).ok_or(rusqlite::Error::InvalidQuery)?,
                        file_name: row.get(2)?,
                    })
                })
                .optional()
        })
        .collect()
}

fn provider_matches(connection: &Connection, hash: &Sha1) -> rusqlite::Result<ProviderMatches> {
    let mut query = connection.prepare_cached(
        "SELECT lookup.version_ref, version.project_ref
        FROM file_lookup lookup JOIN version USING (version_ref)
        WHERE lookup.sha1 = ?1",
    )?;
    let rows = query.query_map([hash.as_str()], |row| {
        Ok(CatalogMatch {
            version: version_ref(row, 0)?.ok_or(rusqlite::Error::InvalidQuery)?,
            project: project_ref(row, 1)?,
        })
    })?;
    let mut matches = ProviderMatches::default();
    for row in rows {
        let matched = row?;
        match matched.version.platform() {
            Some(Platform::Modrinth) => matches.modrinth = Some(matched),
            Some(Platform::CurseForge) => matches.curseforge = Some(matched),
            None => {}
        }
    }
    Ok(matches)
}

fn icon_sources(
    connection: &Connection,
    hashes: &[Sha1],
) -> rusqlite::Result<Vec<(ProjectRef, String)>> {
    let projects: BTreeSet<_> = installed_matches(connection, hashes)?
        .into_iter()
        .flatten()
        .map(|entry| entry.project)
        .collect();
    let mut query = connection.prepare_cached(
        "SELECT icon_url FROM project WHERE project_ref = ?1 AND icon_url IS NOT NULL",
    )?;
    let mut sources = Vec::new();
    for project in projects {
        sources.extend(
            query
                .query_row([project.as_str()], |row| row.get(0))
                .optional()?
                .map(|url| (project, url)),
        );
    }
    Ok(sources)
}

fn describe(
    connection: &Connection,
    sha1: &Sha1,
    target: Option<&Target>,
    now: i64,
) -> Result<Description, IndexError> {
    let lookups = provider_lookups(connection, sha1)?;
    let mut description = Description {
        identities: super::identities::identities(connection, sha1)?,
        modrinth_lookup_needed: !lookup_fresh(lookups.modrinth.as_ref(), Freshen::Expired, now),
        curseforge_lookup_needed: !lookup_fresh(lookups.curseforge.as_ref(), Freshen::Expired, now),
        ..Description::default()
    };
    let Some((platform, reference)) = lookups.preferred() else {
        description.unmatched = lookups.unmatched();
        return Ok(description);
    };
    let Some(version) = version(connection, Some(reference))? else {
        return Ok(description);
    };
    description.platform = Some(platform);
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
    let key = UpdateKey::new(installed.project.clone(), target, sha1);
    let Some((reference, expires)) = update(connection, &key)? else {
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

struct ProviderLookups {
    modrinth: Option<LookupRow>,
    curseforge: Option<LookupRow>,
}

impl ProviderLookups {
    fn preferred(&self) -> Option<(Platform, &VersionRef)> {
        // The first provider with a recorded match wins.
        if let Some(reference) = self.modrinth.as_ref().and_then(|row| row.0.as_ref()) {
            return Some((Platform::Modrinth, reference));
        }
        self.curseforge
            .as_ref()
            .and_then(|row| row.0.as_ref())
            .map(|reference| (Platform::CurseForge, reference))
    }

    fn unmatched(&self) -> bool {
        self.modrinth.as_ref().is_some_and(lookup_missed)
            && self.curseforge.as_ref().is_some_and(lookup_missed)
    }
}

fn provider_lookups(connection: &Connection, hash: &Sha1) -> rusqlite::Result<ProviderLookups> {
    let modrinth = lookup(connection, hash, Platform::Modrinth)?;
    let curseforge = lookup(connection, hash, Platform::CurseForge)?;
    Ok(ProviderLookups {
        modrinth,
        curseforge,
    })
}

fn lookup_missed(row: &LookupRow) -> bool {
    row.0.is_none()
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
        .query_row(params![sha1.as_str(), platform.to_string()], |row| {
            Ok((version_ref(row, 0)?, row.get(1)?))
        })
        .optional()
}

fn update(
    connection: &Connection,
    key: &UpdateKey,
) -> rusqlite::Result<Option<(Option<VersionRef>, i64)>> {
    connection.prepare_cached("SELECT latest_version_ref, expires_at FROM update_check WHERE project_ref = ?1 AND target = ?2 AND installed_sha1 = ?3")?
        .query_row(params![key.project.as_str(), key.target.key(), key.hash_key()], |row| Ok((version_ref(row, 0)?, row.get(1)?))).optional()
}

fn stored_update_key(project: &ProjectRef, target: &str, hash: &str) -> Option<UpdateKey> {
    let installed_sha1 = if hash.is_empty() {
        None
    } else {
        Some(hash.parse().ok()?)
    };
    Some(UpdateKey {
        project: project.clone(),
        target: Target::stored(target)?,
        installed_sha1,
    })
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
        "SELECT project_ref, dependency_version_ref, kind FROM version_dependency WHERE version_ref = ?1 ORDER BY rowid",
    )?;
    query
        .query_map([version.as_str()], |row| {
            let project = reference(row, 0, ProjectRef::parse)?;
            let version = version_ref(row, 1)?;
            let kind = DependencyKind::stored(row.get(2)?).ok_or(rusqlite::Error::InvalidQuery)?;
            Ok(Dependency {
                project,
                version,
                kind,
            })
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
        project: project_ref(row, 0)?,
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
