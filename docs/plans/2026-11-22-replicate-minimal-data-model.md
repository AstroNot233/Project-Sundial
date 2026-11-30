<!-- SPDX-FileCopyrightText: 2026 The Superlogical Authors -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Replicating the reference's data model: the minimal set

> Scope: eight of the reference's 108 tables, mapped onto this project's
> versioned JSON documents and the planned instance content cache.
> Reference: Axolotl `v1.11.2-beta.2`, `packages/app-lib/migrations/`.

## What the reference actually has

154 migrations producing 108 tables. The domains are uneven: 27 `instance_*`,
14 `resource*`, 8 `synced*`, 8 `content_*`, then a long tail of AI providers,
translation caches, screenshot grouping and telemetry.

Reproducing all of it would import a decade of accretion. The minimal set is
the part our verified launch path actually reads.

## The eight tables, and what each is for

| Reference table | Why it is in the minimal set |
|---|---|
| `instances` | Identity, path, name, icon, timestamps, playtime |
| `instance_links` | Which external project a instance came from |
| `instance_files` | Per-file index: relative path, sha1, size, missing flag |
| `settings` | Single-row document, `id = 0` check constraint |
| `java_versions` | The user's chosen runtime per major version |
| `discovered_javas` | Cache of found runtimes, keyed by path |
| `install_jobs` | Job status plus a JSONB `state` |
| `install_job_items` | Per-item progress within a job |

Two of them carry a lesson worth keeping: `settings` is a single row enforced
by `CHECK (id = 0)`, and `install_jobs.state` is an opaque JSONB blob so a job's
internals never enter the schema.

## Shape on our side

Launcher records use versioned JSON documents. AXO-8 plans separate caches
for local file digests and remote catalog metadata.

```
<DataPath::Root>/
  profiles/<id>/.axlprofile        # was: instances row (+ instance_links)
  profiles/<id>/.axlcache          # planned: local instance file digests
  data/content.db                  # planned: shared catalog metadata (SQLite)
  settings.json                    # was: settings row
  javas.json                       # was: java_versions + discovered_javas
  jobs/<id>.json                   # was: install_jobs row (+ items inline)
```

### `instances` → `.axlprofile`

Reference columns mapped, with what we drop and why:

| Column | Ours | Note |
|---|---|---|
| `id`, `path`, `name`, `icon_path` | keep | `path` becomes the directory name's parent |
| `created`, `modified`, `last_played` | keep | Unix milliseconds, as the reference stores them |
| `submitted_time_played`, `recent_time_played` | keep | Two counters, not one |
| `install_stage` | keep | Needed to tell a half-installed instance from a ready one |
| `update_channel`, `launcher_feature_version` | **drop** | Versioning our own schema replaces both |
| `applied_content_set_id` | **drop** | References content sets, outside this set |

`instance_links` folds in as an optional `source` object that records the
pack provider, project ID, version ID and file name.

### `instance_files` → `.axlcache` (planned)

AXO-8 scans the instance directory and keeps a per-instance TSV cache keyed
by relative path. Each row records size, modification time in nanoseconds
and SHA-1 when available. The scan derives enabled state from the file name
and removes rows for files that have disappeared. A shared `content.db`
caches provider matches, project and version metadata, and update checks.

### `settings` → `settings.json`

Ours already exists with `theme`. This adds the fields the reference's row has
and we will use: `max_concurrent_downloads`, `max_concurrent_writes`,
`default_page`, `telemetry`, and per-source download mirrors. Everything else
in the reference's 60-plus columns stays out until a feature needs it.

### `java_versions` + `discovered_javas` → `javas.json`

Two documents in one file: `chosen` (major → path) and `discovered` (path →
details). The reference keeps them apart because one is user intent and the
other is a cache; keeping that distinction inside one file preserves it
without a second read.

`discovered_javas.file_size` and `file_mtime_ms` are the cache's validity
check — keep both.

### `install_jobs` + `install_job_items` → `jobs/<id>.json`

`status` stays a field; `state` stays an opaque JSON object, exactly as the
reference keeps it, because a job's internals change more often than its
envelope. Items nest inside the job: they are never queried apart from it.

## Order of work

1. `state::profile` — the instance marker with its optional pack `source`.
2. `state::javas` — chosen and discovered, with the size/mtime cache check.
3. `state::jobs` — a job document with an opaque state and inline items.
4. `settings` — add the concurrency and mirror fields.
5. AXO-8 — the local file digest cache and shared catalog cache.

The JSON documents use `schema_version` and refuse writes to a newer schema.
AXO-8's caches can be rebuilt from the filesystem and catalog providers.

## What the full-range run found (added after the first implementation)

The data model alone does not carry a version from download to launch. Running
the chain against real data — 1.5.2, 1.6.4, 1.21.11, and a real NeoForge
1.20.2 profile — surfaced three things that had to be built or corrected
alongside it. None of them is a data-model question, but all of them are part
of "下载、补丁、校验、启动" and would have been discovered one crash at a time:

1. **Java selection follows the document, not the environment.** 26.3 states
   `javaVersion.majorVersion: 25`; launching it on the Java 21 that was first
   on `PATH` failed with `UnsupportedClassVersionError` (class file 69 vs 65).
   `SystemJava::executable_for` now answers only for a runtime whose `release`
   file reports the required major. A caller's explicit preference is still
   honoured as given, so a deliberate choice is never silently overridden.

2. **A native classifier jar is a classpath entry as well as an extraction
   source.** Excluding it from the classpath started 26.3 and killed it inside
   LWJGL with `Failed to locate library: lwjgl.dll`. `docs/game-format-changes.md`
   §5 already stated the rule; the classpath builder contradicted it.

3. **Loader profiles need a patch stage, not just inheritance.** NeoForge's
   client jar does not exist until its `processors` run. The runner resolves
   `{NAME}` from `data` plus five launcher-supplied values (`SIDE`,
   `MINECRAFT_JAR`, `MINECRAFT_VERSION`, `ROOT`, `LIBRARY_DIR`), `[coord]` to a
   library path, and skips a step whose outputs are current — including the
   `binarypatcher` case, whose output is only named on its own command line.

Verified end to end on this machine: 1.21.11 (4670 files, all SHA-1 checked,
4593 assets), 1.6.4 (`virtual/legacy` tree, 1120 files), 1.5.2 (`resources/`
tree, 749 files), NeoForge 1.20.2 (six client processors, producing
`neoforge-20.2.93-client.jar`), and 26.3 actually reaching the game window with
LWJGL 3.4.3 and its sound engine started.

## What this deliberately does not do

- No content sets, resources, synchronisation, telemetry events, AI settings,
  translation caches or screenshot grouping. Those are separate features with
  their own data, not part of "list an instance and launch it".
- No compatibility with the reference's database itself. Reading an Axolotl
  install's SQLite file is a conversion, which belongs in an external tool.

## Open questions

The reference stores timestamps as Unix milliseconds. An external converter
would need to map those timestamps to each destination field's format.
