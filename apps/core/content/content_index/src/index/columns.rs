// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_domain::content::{ProjectRef, VersionRef};
use rusqlite::Row;

pub(super) fn version_ref(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<VersionRef>> {
    reference(row, column, VersionRef::parse)
}

pub(super) fn project_ref(row: &Row<'_>, column: usize) -> rusqlite::Result<ProjectRef> {
    reference(row, column, ProjectRef::parse)?.ok_or(rusqlite::Error::InvalidQuery)
}

pub(super) fn reference<T>(
    row: &Row<'_>,
    column: usize,
    parse: impl FnOnce(&str) -> Option<T>,
) -> rusqlite::Result<Option<T>> {
    row.get::<_, Option<String>>(column)?
        .map(|value| parse(&value).ok_or(rusqlite::Error::InvalidQuery))
        .transpose()
}
