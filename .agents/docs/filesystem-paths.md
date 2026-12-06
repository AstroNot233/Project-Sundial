# Filesystem path policy

`axlauncher_storage` is the only public entry point for launcher path
configuration and managed locations. Its internal `axlauncher_storage_layout`
crate implements the layout. Applications call through `axlauncher_core::storage`;
other systems never depend on layout directly. Document owners still read,
validate, and write their own documents. In particular, use
`state::load_settings` and `state::update_settings` for existing preferences,
`core::desktop::accounts` for account operations, and the Java-selection APIs
in `state` for Java preferences.

## Resolved paths

The [data directory layout](../../docs/architecture/data-directory-layout.md)
defines storage layers, startup precedence and the worker snapshot.

| Location | Default | API |
| --- | --- | --- |
| Active application data | L0 in installed mode or L2 in portable mode | `DataDir::path(DataPath::Root)` |
| Shared content metadata cache | L0 `.axolotl/data/content.db` | `DataDir::path(DataPath::ContentIndex)` |
| Bundled content names | `content-names.sqlite3` under the launcher cache directory | `Document::ContentNamesIndex` with `DataDir::path(DataPath::Cache)` |
| Axolotl instance content | `.axlcache` and `.axl-staging` in the instance | `ManagedFile::InstanceContentCache` and `ManagedFile::InstanceContentStaging` |
| Minecraft instance content | `.axolotl/content-cache` and `.axolotl/content-staging` under the physical game directory | `minecraft_instances::ContentLocation` using `ManagedFile::MinecraftContentCache` and `ManagedFile::MinecraftContentStaging` |
| Content replacement backup | `<old name>.axl-old` beside the old mod | `ManagedFile::ReplacedContent` |
| Content project icons | `content-icon` in the launcher cache | `DataDir::path(DataPath::ContentIcons)` and `ManagedFile::ContentIcon` |
| Launcher cache | L0 `.axolotl/cache` | `DataDir::path(DataPath::Cache)` |
| Launcher logs | L1 `.axolotl/logs` | `DataDir::path(DataPath::Logs)` |
| Axolotl workspace | L2 `.axolotl` | `DataDir::path(DataPath::Workspace)` |
| Axolotl instances | `profiles` under the workspace | `DataDir::path(DataPath::Profiles)` |
| Archive registry | L1 `.axolotl/archives.json` and `.axolotl/archives.lock` | `Document::Archives` |
| Rollout state | L1 `.axolotl/rollout.json` and `.axolotl/rollout.lock` | `Document::Rollout` |
| Launcher accounts | L1 `.axolotl/launchers.json` and `.axolotl/launchers.lock` | `Document::Launchers` |
| Java catalog | L1 `.axolotl/javas.json` and `.axolotl/javas.lock` | `Document::JavaCatalog` |
| Archive identity | L2 `.axolotl/archive.json` and `.axolotl/archive.lock` | `Document::Archive` |
| Launcher settings | L2 `.axolotl/settings.json` and `.axolotl/settings.lock` | `Document::Settings` |
| Minecraft identity | L3 `.axolotl/identity.json` | `Document::Identity` |
| Minecraft account preferences | L3 `.axolotl/preferences.json` | `Document::Preferences` |
| Minecraft account cosmetics | L3 `.axolotl/cosmetics` | `ManagedFile::AccountCosmetics` |
| Shared game tree | `.axolotl/share` under L0 when installed or L2 when portable | `DataDir::game()` |
| Shared native archive cache | `natives/archive` under the game tree | `GameDir::native_classifier_archive()` |
| Third-party authentication agent | `authlib-injector/authlib-injector-1.2.8.jar` under the game tree | `DataDir::path(DataPath::AuthAgent)` |
| Launcher temporary directory | A private `AXLauncher-*` directory per operation under L0 `.axolotl/tmp` | `DataDir::scratch(ScratchSpace::Task)` (`DataPath::Temp` selects its parent) |
| Worker library temporary directory | A private `AXLauncher-*` directory per worker under the launcher cache's `workers` directory | `DataDir::scratch(ScratchSpace::Worker)` |

`startup_data_dir()` resolves the desktop snapshot before logging. Tests
and standalone tools use `DataDir::isolated()` for an explicit installed root.
Each operation keeps its immutable snapshot. Workers reconstruct snapshots
from host-supplied roots without probing the environment again. Workers use
the host-selected device-user ID to scope L1 documents and the archive root to
scope L2 and L3 documents.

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
