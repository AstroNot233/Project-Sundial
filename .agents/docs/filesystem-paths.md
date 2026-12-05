# Filesystem path policy

`axlauncher_storage` is the only public entry point for launcher path
configuration and managed locations. Its internal `axlauncher_storage_layout`
crate implements the layout. Applications call through `axlauncher_core::storage`;
other systems never depend on layout directly. Document owners still read,
validate, and write their own documents. In particular, use
`state::load_settings` and `state::update_settings` for existing preferences,
`core::desktop::accounts` for account operations, and the Java-selection APIs
in `state` for Java preferences.

## Roots and overrides

| Location | Default | API |
| --- | --- | --- |
| Launcher application data | `AXLauncher` under the system user data directory | `DataDir::path(DataPath::Root)` |
| Shared content metadata cache | `data/content.db` under the application data directory | `DataDir::path(DataPath::ContentIndex)` |
| Bundled content names | `content-names.sqlite3` under the launcher cache directory | `Document::ContentNamesIndex` with `DataDir::path(DataPath::Cache)` |
| Axolotl instance content | `.axlcache` and `.axl-staging` in the instance | `ManagedFile::InstanceContentCache` and `ManagedFile::InstanceContentStaging` |
| Minecraft instance content | `.axolotl/content-cache` and `.axolotl/content-staging` under the physical game directory | `minecraft_instances::ContentLocation` using `ManagedFile::MinecraftContentCache` and `ManagedFile::MinecraftContentStaging` |
| Content replacement backup | `<old name>.axl-old` beside the old mod | `ManagedFile::ReplacedContent` |
| Content project icons | An index-specific directory under `content-icon` in the launcher cache | `DataDir::path(DataPath::ContentIcons)`, `ManagedFile::ContentIconIndex` and `ManagedFile::ContentIcon` |
| Launcher cache | `AXLauncher` under the system cache directory | `DataDir::path(DataPath::Cache)` |
| Launcher logs | `logs` under the application data directory | `DataDir::path(DataPath::Logs)` |
| Axolotl workspace | `.axolotl` under the application data directory | `DataDir::path(DataPath::Workspace)` |
| Axolotl instances | `profiles` under the workspace | `DataDir::path(DataPath::Profiles)` |
| Shared game tree | `meta` under the workspace | `DataDir::game()` |
| Historical native archive cache | `cache/minecraft-natives` under the workspace | `GameDir::native_classifier_archive()` |
| Third-party authentication agent | `authlib-injector/authlib-injector-1.2.8.jar` under the launcher cache | `DataDir::path(DataPath::AuthAgent)` |
| Launcher temporary directory | A private `AXLauncher-*` directory per operation in the system temporary directory | `DataDir::scratch(ScratchSpace::Task)` (`DataPath::Temp` selects its parent) |
| Worker library temporary directory | A private `AXLauncher-*` directory per worker under the launcher cache's `workers` directory | `DataDir::scratch(ScratchSpace::Worker)` |

`DataDir::from_environment()` resolves startup defaults once. A nonempty
`AXLAUNCHER_DATA_DIR` takes precedence over the platform defaults and keeps
the application data, cache, instances, and scratch files under one root.
`DataDir::isolated()` applies the same layout to an explicit root, without
consulting the environment. Tests and standalone tools can use this form.
When a required system location is unavailable, report the failure and let
the caller select an explicit root; do not guess a working-directory fallback.

`DataDir::set_directory(kind, Some(path))` applies an override for that
snapshot. `None` resets that directory to its default. Relative inputs are
resolved at the time of selection; empty inputs and existing non-directories
are rejected. An override does not change system settings, create or move
data, or persist across restarts. Work that has already started keeps the
snapshot it received. Callers must not rebuild one from the app data path:
that would discard other overrides.
Workers reconstruct the host's resolved roots without probing them again.
An unavailable directory is reported when an operation accesses it. For
example, a disconnected task scratch directory does not prevent the use of
worker scratch under the cache.

Changing app data also changes the default workspace. The desktop app reads
the workspace preference from settings at startup and whenever it changes the
app data root. Changing the workspace selects another location for instances
and the shared game tree. Cache and scratch defaults follow app data only in
isolated mode. Otherwise they keep their platform defaults.

The account document uses the active app data root, including in portable
packaging. The account worker scopes records to the current device and OS
principal; moving a data directory does not move that principal's saved
accounts or system credentials to another machine or user.

The worker keeps a device-user binding in `AXLauncher/device-users` under
the platform's local user configuration directory, independent of
`AXLAUNCHER_DATA_DIR`. It prefers the OS-derived device-user digest. When
the machine ID is unavailable, it reuses the existing binding or creates
a random installation namespace. An installation namespace stays stable
when the native ID becomes available, then binds to that ID. A different
native ID cannot claim an already-bound installation namespace.

## Layout and filesystem operations

- Use `DataDir::game()` for the shared Minecraft tree, including the cache
  location used by both installation and native extraction. Use
  `ManagedFile::InstanceRuntime` for a portable instance tree. Pass that path
  to `GameDir::new()` with `GameLayout::Axolotl`, which keeps archives in its
  Maven tree. Use `GameLayout::Minecraft` and the launcher cache for a
  registered Minecraft tree. Use `GameDir::natives()` for extraction paths.
- Resolve physical Minecraft registration paths through
  `storage::canonical_game_path`. Where Windows can represent the path in
  ordinary drive-letter form, use that form for game and installer classpaths.
- Use `GameDir::version_path` and `GameDir::asset_path` for version and index
  locations. Pass a `GameDir` to the version reader so it resolves both the
  requested document and its ancestors in the same tree. Use
  `AssetPath::Resources` with the game's working directory for flat resources.
- Use `GameDir::native_classifier_archive()` for archives selected from the
  manifest's `downloads.classifiers` map. In a shared tree, a classifier
  with a usable SHA-1 lives only in the cache. Trees without a shared cache
  and classifiers without a usable hash use the manifest's Maven path.
  Do not look for a copy in another location.
- Use `Document` for writer coordination and paths of transactional documents,
  and `ManagedFile` for other fixed file locations. Its Minecraft variants name
  launcher-private paths in native Minecraft trees. Acquire game-tree and
  native extraction locks through `GameDir::lock`, never by opening a lock
  file at the call site. `Document::Profile` stores a separate lock for each
  instance directory in a `.profile-lock-*` file beside the instance. Keep
  lock files in place so concurrent writers to a restored instance acquire the
  same lock.
- Use `ManagedFile::RuntimePackedObject` for a packed Java runtime object.
  It is keyed by its destination inside the component’s `RuntimeStaging`
  directory. Keep the storage-owned runtime lock through placement and any
  relayed writes still settling.
- Use `ContentWriterLock` for content writes. In a Minecraft root the lock
  lives under the root's `.axolotl/locks/` and is keyed by the physical game
  directory. The launch holds shared game-use access for the same directory
  until the child exits. A moved version folder carries no open lock file.
- Create disposable scratch space through storage. Keep atomic writes,
  download staging, and profile publication beside the destination when they
  rely on a rename. The application scratch root is not a substitute for
  same-filesystem staging.
- Extract bundled worker libraries into `DataDir::scratch(ScratchSpace::Worker)` and use
  `WorkerLibrary::path` for their filenames. Native libraries require
  executable mappings; the worker cache is independent of the temporary
  location, which may use `noexec`. Report a load failure if the cache itself
  disallows those mappings. Retain the scratch handle until the process has
  exited and the operating system has released the library.
- A user-selected file and a validated path supplied by a manifest, Maven
  coordinate, or archive are inputs, not launcher defaults. Their readers
  retain responsibility for validation. Fixed paths in a JDK, Minecraft
  save, or external archive remain part of that format; they are not
  independently configurable launcher directories.
- File logging keeps flat daily files inside one-level functional module
  directories below `DataPath::Logs`, for example
  `logs/network/main-2026-12-01.log`. The observability crate receives that
  root as a path and opens it through retained capability handles; it does not
  resolve launcher directories itself. The desktop passes its resolved root and
  worker kind to a spawned worker as `AXLAUNCHER_LOG_ROOT` and
  `AXLAUNCHER_LOG_KIND`; the worker library uses that handoff instead of
  resolving `DataPath::Logs` independently.

## Enforcement

`cargo nextest run --locked -p axlauncher_policy_tests` checks production Rust
under `backend/`, `frontend/`, the platform shells in `host/`, `shared/`, and
`tools/`, including target-gated code and build
scripts. It rejects directory discovery outside storage and hard-coded local
paths in common construction and filesystem calls. The crate-boundary test
also restricts directory-discovery dependencies to storage. These checks run
in the workspace CI test matrix. Fixtures in `tests/` may use literal paths.

Keep exceptions local to a source file, function, and literal, and explain
why the path cannot use a storage API. The current exceptions cover JDK and
Minecraft save formats, the application secret resolver's launch-directory `.env*`,
filenames private to the standalone converter's generated scratch directory,
and Linux's `/proc/self/exe` process reference for spawning embedded workers.
The check is not a dataflow analyzer; review indirect path assembly against
the same contract.
