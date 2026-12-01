// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use rusqlite::{Connection, OptionalExtension, params};

use crate::PreparedIcon;
use crate::{ProjectRef, Sha1, VersionRef, clock::DAY};

use super::{IndexError, IndexSession, Lookup, ProjectRecord, UpdateRecord, VersionRecord, icons};

const PROJECT_TTL: i64 = 7 * DAY;
const CHECK_TTL: i64 = 2 * DAY;

struct Records<'a> {
    versions: &'a [VersionRecord],
    projects: &'a [ProjectRecord],
    lookups: &'a [Lookup],
    updates: &'a [UpdateRecord],
    fingerprints: &'a [(Sha1, u32)],
}

impl IndexSession<'_> {
    /// Project metadata can advance while its icon source is temporarily unavailable.
    pub fn replace_project(
        &self,
        project: &ProjectRecord,
        versions: &[VersionRecord],
        updates: &[UpdateRecord],
        icon: Option<PreparedIcon>,
    ) -> Result<(), IndexError> {
        self.write(|transaction, now| {
            let records = Records {
                versions,
                projects: std::slice::from_ref(project),
                lookups: &[],
                updates,
                fingerprints: &[],
            };
            self.store_records(transaction, now, records)?;
            self.store_replacement_icon(transaction, project, icon, now)
        })?;
        self.prune_project_icons(&project.reference);
        Ok(())
    }

    fn store_replacement_icon(
        &self,
        connection: &Connection,
        project: &ProjectRecord,
        icon: Option<PreparedIcon>,
        now: i64,
    ) -> Result<(), IndexError> {
        if let Some((url, icon)) = project.icon_url.as_deref().zip(icon) {
            return icons::commit(connection, self.icons(), &project.reference, url, icon, now);
        }
        if project.icon_url.is_some() {
            return Ok(());
        }
        connection
            .prepare_cached("DELETE FROM project_icon WHERE project_ref = ?1")?
            .execute([project.reference.as_str()])?;
        Ok(())
    }
    /// Installs complete metadata and its references in a single transaction.
    pub fn store(
        &self,
        versions: &[VersionRecord],
        projects: &[ProjectRecord],
        lookups: &[Lookup],
        updates: &[UpdateRecord],
    ) -> Result<(), IndexError> {
        self.store_with_fingerprints(versions, projects, lookups, updates, &[])
    }

    pub fn store_with_fingerprints(
        &self,
        versions: &[VersionRecord],
        projects: &[ProjectRecord],
        lookups: &[Lookup],
        updates: &[UpdateRecord],
        fingerprints: &[(Sha1, u32)],
    ) -> Result<(), IndexError> {
        let records = Records {
            versions,
            projects,
            lookups,
            updates,
            fingerprints,
        };
        self.write(|transaction, now| self.store_records(transaction, now, records))
    }

    fn store_records(
        &self,
        transaction: &Connection,
        now: i64,
        records: Records<'_>,
    ) -> Result<(), IndexError> {
        for version in records.versions {
            store_version(transaction, version, now)?;
        }
        for project in records.projects {
            store_project(transaction, project, now, self.ttl(now, PROJECT_TTL))?;
        }
        for lookup in records.lookups {
            let expires = lookup.version.is_none().then(|| self.ttl(now, CHECK_TTL));
            store_lookup(transaction, lookup, now, expires)?;
        }
        for update in records.updates {
            store_update(transaction, update, now, self.ttl(now, CHECK_TTL))?;
        }
        for (sha1, fingerprint) in records.fingerprints {
            store_fingerprint(transaction, sha1, *fingerprint, now)?;
        }
        Ok(())
    }

    pub fn touch(&self, hashes: &[Sha1]) -> Result<(), IndexError> {
        self.write(|transaction, now| {
            hashes
                .iter()
                .try_for_each(|sha1| touch(transaction, sha1, now))
        })
    }

    pub fn store_fingerprint(&self, sha1: &Sha1, fingerprint: u32) -> Result<(), IndexError> {
        self.write(|transaction, now| store_fingerprint(transaction, sha1, fingerprint, now))
    }
}

fn store_fingerprint(
    connection: &Connection,
    sha1: &Sha1,
    fingerprint: u32,
    now: i64,
) -> Result<(), IndexError> {
    touch(connection, sha1, now)?;
    connection
        .prepare_cached("UPDATE file SET fingerprint = ?1 WHERE sha1 = ?2")?
        .execute(params![fingerprint, sha1.as_str()])?;
    Ok(())
}

fn touch(connection: &Connection, sha1: &Sha1, now: i64) -> Result<(), IndexError> {
    connection
        .prepare_cached(
            "INSERT INTO file(sha1, seen_at) VALUES (?1, ?2)
        ON CONFLICT(sha1) DO UPDATE SET seen_at = excluded.seen_at WHERE file.seen_at <= ?3",
        )?
        .execute(params![sha1.as_str(), now, now.saturating_sub(DAY)])?;
    Ok(())
}

fn store_version(
    connection: &Connection,
    version: &VersionRecord,
    now: i64,
) -> Result<(), IndexError> {
    if version.label.trim().is_empty() {
        return Err(IndexError::Incomplete);
    }
    connection.prepare_cached("INSERT INTO version VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
        ON CONFLICT(version_ref) DO UPDATE SET project_ref = excluded.project_ref, label = excluded.label,
        channel = excluded.channel, published_at = excluded.published_at, primary_sha1 = excluded.primary_sha1,
        file_name = excluded.file_name, loaders = excluded.loaders, game_versions = excluded.game_versions,
        fetched_at = excluded.fetched_at")?.execute(params![
            version.reference.as_str(), version.project.as_str(), version.label, version.channel.as_str(),
            version.published_at, version.primary_sha1.as_ref().map(Sha1::as_str), version.file_name,
            serde_json::to_string(&version.loaders)?, serde_json::to_string(&version.game_versions)?, now,
        ])?;
    connection
        .prepare_cached("DELETE FROM version_dependency WHERE version_ref = ?1")?
        .execute([version.reference.as_str()])?;
    let mut insert =
        connection.prepare_cached("INSERT INTO version_dependency VALUES (?1, ?2, ?3)")?;
    for dependency in &version.dependencies {
        insert.execute(params![
            version.reference.as_str(),
            dependency.project.as_ref().map(ProjectRef::as_str),
            dependency.kind as u8,
        ])?;
    }
    Ok(())
}

fn store_project(
    connection: &Connection,
    project: &ProjectRecord,
    now: i64,
    expires: i64,
) -> Result<(), IndexError> {
    if project.slug.trim().is_empty() || project.name.trim().is_empty() {
        return Err(IndexError::Incomplete);
    }
    let latest = checked_ref(
        connection,
        project.latest.as_ref(),
        Some(project.reference.as_str()),
    )?;
    connection.prepare_cached("INSERT INTO project VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
        ON CONFLICT(project_ref) DO UPDATE SET slug = excluded.slug, name = excluded.name,
        authors = excluded.authors, icon_url = excluded.icon_url, latest_version_ref = excluded.latest_version_ref,
        fetched_at = excluded.fetched_at, expires_at = excluded.expires_at")?.execute(params![
            project.reference.as_str(), project.slug, project.name, serde_json::to_string(&project.authors)?,
            project.icon_url, latest, now, expires,
        ])?;
    Ok(())
}

fn store_lookup(
    connection: &Connection,
    lookup: &Lookup,
    now: i64,
    expires: Option<i64>,
) -> Result<(), IndexError> {
    touch(connection, &lookup.sha1, now)?;
    let version = checked_ref(connection, lookup.version.as_ref(), None)?;
    connection
        .prepare_cached(
            "INSERT INTO file_lookup VALUES (?1, ?2, ?3, ?4, ?5)
        ON CONFLICT(sha1, platform) DO UPDATE SET version_ref = excluded.version_ref,
        checked_at = excluded.checked_at, expires_at = excluded.expires_at",
        )?
        .execute(params![
            lookup.sha1.as_str(),
            lookup.platform.as_str(),
            version,
            now,
            expires
        ])?;
    Ok(())
}

fn store_update(
    connection: &Connection,
    update: &UpdateRecord,
    now: i64,
    expires: i64,
) -> Result<(), IndexError> {
    let latest = checked_ref(
        connection,
        update.latest.as_ref(),
        Some(update.key.project.as_str()),
    )?;
    connection.prepare_cached("INSERT INTO update_check VALUES (?1, ?2, ?3, ?4, ?5, ?6)
        ON CONFLICT(project_ref, target, installed_sha1) DO UPDATE SET latest_version_ref = excluded.latest_version_ref,
        checked_at = excluded.checked_at, expires_at = excluded.expires_at")?
        .execute(params![update.key.project.as_str(), update.key.target.key(), update.key.hash_key(), latest, now, expires])?;
    Ok(())
}

fn checked_ref<'a>(
    connection: &Connection,
    version: Option<&'a VersionRef>,
    project: Option<&str>,
) -> Result<Option<&'a str>, IndexError> {
    let Some(reference) = version.map(VersionRef::as_str) else {
        return Ok(None);
    };
    let owner: Option<String> = connection
        .prepare_cached("SELECT project_ref FROM version WHERE version_ref = ?1")?
        .query_row([reference], |row| row.get(0))
        .optional()?;
    let owner = owner.ok_or(IndexError::Incomplete)?;
    if project.is_some_and(|project| owner != project) {
        return Err(IndexError::Incomplete);
    }
    Ok(Some(reference))
}
