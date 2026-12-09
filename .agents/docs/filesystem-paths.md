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
| Launcher configuration root | `%LOCALAPPDATA%\AXLauncher` | `DataDir::path(DataPath::Config)` |
| Launcher documents | `settings/*.json` and matching locks | `DataDir::document()` and `DataDir::lock_document()` |
| Workspace and registrations | `settings/locations.json` | `Document::Locations` |
| Shared content metadata cache | `content.db` under the machine cache | `DataDir::path(DataPath::ContentIndex)` |
| Bundled content names | `content-names.sqlite3` under the machine cache | `DataDir::document(Document::ContentNamesIndex)` |
| Managed Java runtimes | `meta/runtimes` under the workspace | `DataDir::path(DataPath::JavaVersions)` |
| Minecraft instance content | `AXLauncher/content-cache` and `AXLauncher/content-staging` under the physical game directory | `minecraft_instances::ContentLocation` and `ManagedFile` |
| Modpack file ownership | `.axlpack` in a workspace profile or `AXLauncher/pack-lock.json` in an isolated Minecraft version | `ManagedFile::InstancePackLock` and `ManagedFile::MinecraftPackLock` |
| User files displaced by a modpack upgrade | `.axl-pack-backup` inside the upgraded instance | `ManagedFile::InstancePackBackup` |
| Native pack upgrade payload | `pack-payload` inside the private native version stage | `ManagedFile::MinecraftUpgradePayload` |
| Content replacement backup | `<old name>.axl-old` beside the old mod | `ManagedFile::ReplacedContent` |
| Content project icons | An index-specific directory under `content-icon` in the machine cache | `DataDir::path(DataPath::ContentIcons)` |
| Launcher cache | `AXLauncher` under the platform cache | `DataDir::path(DataPath::Cache)` |
| Launcher logs | `logs` under the configuration root | `DataDir::path(DataPath::Logs)` |
| Axolotl workspace | `.axolotl` under configuration, or the portable root | `DataDir::path(DataPath::Workspace)` |
| Axolotl instances | `profiles` under the workspace | `DataDir::path(DataPath::Profiles)` |
| Shared game tree | `meta` under the workspace | `DataDir::game()` |
| Historical native archive cache | `meta/minecraft-natives` under the workspace | `GameDir::native_classifier_archive()` |
| Third-party authentication agent | `authlib-injector/authlib-injector-1.2.8.jar` under the machine cache | `DataDir::path(DataPath::AuthAgent)` |
| Launcher temporary directory | A private `AXLauncher-*` directory per operation in system temporary storage | `DataDir::scratch(ScratchSpace::Task)` |
| Worker library temporary directory | A private `AXLauncher-*` directory per worker under machine cache `workers` | `DataDir::scratch(ScratchSpace::Worker)` |

`DataDir::startup()` selects Installed or Isolated mode, and Portable mode on
Windows. Installed configuration documents live in `%LOCALAPPDATA%\AXLauncher\settings`.
Its workspace defaults to `%LOCALAPPDATA%\AXLauncher\.axolotl`. Cache uses
the platform cache location. When that location is `%LOCALAPPDATA%`, cache
files use `%LOCALAPPDATA%\AXLauncher\cache`. A real `.axolotl` directory
beside the Windows executable selects Portable mode. The directory holds both
configuration and the workspace. Machine cache and scratch remain on their
platform locations. A nonempty `AXLAUNCHER_DATA_DIR` selects Isolated mode and
places configuration, cache, workspace and scratch under that root. Tests and
standalone tools can use `DataDir::isolated()` without reading the environment.
Missing platform directories and unusable portable roots are errors.

The settings service records an installed workspace override in
`settings/locations.json` alongside Minecraft-root registrations. A selection
leaves the running session on its active workspace and records a `Requested`
change for the next start. An existing workspace is selected as-is, preserving
the former workspace. A missing or empty destination receives a move. The
user can cancel a requested change from settings before restarting. Portable
and isolated modes have a fixed workspace.

Core applies a pending change before instance discovery. Game launches and
installations verify the saved workspace under a shared lock in configuration.
They retain the lock through process exit and completion of installation
writes. Relocation takes the exclusive lock and scans processes for the data
root's launch marker to find games that outlive their launcher. Storage renames
the workspace on the same volume. Across volumes it flushes the copied files and compares their contents in a
`.axolotl-move-<key>-<random>` directory beside the destination, then publishes
it with a rename. A retry clears staging left by the same move.
After publication, State records the destination as active and changes the
pending stage to `Cleanup`. Core rebases stored Java paths and asks Storage to
remove the old workspace after verifying that the destination contains its
remaining data. Cleanup failures leave the destination active, show a notice
and retry on the next start. Startup reports an unavailable active
custom workspace as a storage failure. Workers reconstruct the resolved roots
received from the host.

Settings, accounts, Java preferences and locations use documents under
`<Config>/settings`. Resolve their paths and writer locks through `DataDir`.
The account worker scopes records to the current device and OS principal. The
device-user binding lives at `<Config>/device-users` in Installed and Isolated
modes. Portable mode keeps the binding under the host's
`%LOCALAPPDATA%\AXLauncher\device-users`, independent of the copied launcher.
The account document follows the active configuration root.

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
  lives under the root's `AXLauncher/locks/` and is keyed by the physical game
  directory. The launch holds shared game-use access for the same directory
  until the child exits. A moved version folder carries no open lock file.
- Use `GameAccess::WriteInstanceSettings` for native sidecar read-modify-write
  operations. The lock remains in the registered root's `AXLauncher/locks/`
  directory when a version folder moves.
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
Minecraft save formats, the application secret resolver's launch-directory
`.env*`, and filenames private to the standalone converter's scratch directory.
The check is not a dataflow analyzer; review indirect path assembly against
the same contract.
