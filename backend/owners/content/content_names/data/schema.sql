-- SPDX-FileCopyrightText: 2026 Axolotl Team
-- SPDX-License-Identifier: GPL-3.0-only

PRAGMA user_version = 1;

CREATE TABLE name (
    id INTEGER PRIMARY KEY,
    zh TEXT NOT NULL,
    en TEXT NOT NULL,
    abbreviations TEXT NOT NULL
) STRICT;

CREATE TABLE project (
    reference TEXT NOT NULL,
    name_id INTEGER NOT NULL REFERENCES name(id),
    PRIMARY KEY (reference, name_id)
) WITHOUT ROWID, STRICT;

CREATE TABLE tag (
    name_id INTEGER NOT NULL REFERENCES name(id),
    value TEXT NOT NULL,
    PRIMARY KEY (name_id, value)
) WITHOUT ROWID, STRICT;

CREATE TABLE project_pair (
    modrinth_ref TEXT NOT NULL,
    curseforge_ref TEXT NOT NULL,
    confidence INTEGER NOT NULL CHECK (confidence IN (0, 1)),
    PRIMARY KEY (modrinth_ref, curseforge_ref)
) WITHOUT ROWID, STRICT;
