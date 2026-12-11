<!-- SPDX-FileCopyrightText: 2026 Axolotl Team -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Native Axolotl and Minecraft instance layouts

Use this specification when implementing discovery, installation, launch, or
instance edits. `minecraft_instances` owns native instance discovery and writes.
Resolve managed files and locks through Storage as described in the
[filesystem path policy](filesystem-paths.md). For external manifests and
loader recipes, see the [Minecraft Java format reference](../../docs/minecraft-java-format-reference.md).

`R` is the game tree. Resolve version documents, inheritance, libraries, and
assets under `R`. `G` is the process working directory and the root for
instance content. Keep each layout’s on-disk format as defined below and
share the launch and installation logic that is independent of the layout.

## Two native layouts

| Aspect | Axolotl layout | Minecraft layout |
| --- | --- | --- |
| Instance document | `profiles/<directory>/.axlprofile` | `versions/<f>/<f>.json` |
| Identity | UUID in the profile | Root ID and folder name |
| Game selection | `game` in the profile | The version document |
| `R` | Workspace `meta/`, or the profile's `.axl-runtime` | The registered root |
| `G` | The profile directory | `versions/<f>` when isolated, otherwise `R` |
| Loader version document | Flattened, with installer processors, data, and tool libraries folded in | Self-contained merged document without installer data |
| Logging configuration | `meta/log_configs/<id>` | `assets/log_configs/<file.id>` |
| Historical native archive | For `meta/`, the workspace SHA-1 cache when a usable SHA-1 exists; otherwise, and for `.axl-runtime`, the Maven path | Maven path under `libraries/` |
| Native extraction | `meta/natives/<id>` | `versions/<f>/<f>-natives` |
| `map_to_resources` | `R/resources` | `G/resources` |
| Install lock | `meta/.install.lock` | `R/AXLauncher/install.lock` |
| Unfinished processor marker | `meta/versions/<id>/.processors-incomplete` | `versions/<f>/AXLauncher/processors-incomplete` |
| Per-instance settings | In `.axlprofile` | `versions/<f>/AXLauncher/instance.json` |
| Content cache and staging | `.axlcache` and `.axl-staging` in the profile | `G/AXLauncher/content-cache` and `G/AXLauncher/content-staging` |
| Unknown schema | `DiscoveryError::UnsupportedSchema` | A discovery issue for that instance; Axolotl leaves the sidecar unwritten |

The Axolotl layout is defined by its current implementation. Changes for the
Minecraft layout do not alter it.

## Axolotl workspace

The workspace holds Axolotl's managed instances and their shared game tree.
Installed mode stores an optional workspace override in
`settings/locations.json`. Without an override, `.axolotl` is under
`%LOCALAPPDATA%\AXLauncher`. Isolated mode uses `<root>/.axolotl` for
`AXLAUNCHER_DATA_DIR=<root>`. Portable mode uses
`<executable directory>/.axolotl` as both configuration root and workspace.

| Use | Location |
| --- | --- |
| Managed instances | `<workspace>/profiles` |
| Shared game tree | `<workspace>/meta` |
| Historical native archive cache | `<workspace>/meta/minecraft-natives` |
| Settings, accounts and Java catalog | `<config>/settings` |
| Managed Java runtimes | `<workspace>/meta/runtimes` |
| Content database, icons, worker libraries, download diagnostics | Machine cache, `DataPath::Cache` |
| Third-party authentication agent | `DataPath::Cache/authlib-injector/` |
| Task scratch | Platform temporary directory |

Installed and Portable modes use the platform cache. On Windows its path is
`%LOCALAPPDATA%\AXLauncher\cache`. Isolated mode uses `<root>/cache`. Worker
libraries need executable mappings, so they stay in the machine cache.
[Path resolution][axolotl-paths] · [Filesystem path policy](filesystem-paths.md) ·
[Game tree paths][axolotl-game-dir] · [Authentication agent][axolotl-auth-agent]

## Minecraft roots

A Minecraft root is a registered `.minecraft`-format directory. The launcher
stores each registration with a stable ID and absolute path in
`settings/locations.json`. A root can start empty. Installation creates
`versions/`, `libraries/`, and `assets/` in it.

- Roots must be disjoint from each other, the workspace, the configuration
  root and the cache.
- A root that is unavailable, such as a disconnected drive, keeps its
  registration and is reported separately. Its instances are absent until it
  returns.
- The instance list merges every root's instances with the workspace's
  profiles. Each entry shows its root. The same folder name can appear in
  several roots.

## Minecraft layout rules

### Discovery

Discovery reads direct children of `R/versions/` and never writes. It skips
entries that are not directories, are links, or contain no files. A folder
with a version document is an instance. Every instance appears in the list,
including versions that other versions inherit from. A folder whose document
cannot be parsed appears with its error.
Skip entries that disappear during a scan. Report other entry-level errors
while keeping the rest of the root visible.

The document is `<f>.json`. When it is absent and the folder contains exactly
one JSON file, that file is the document. In that case the folder name and the
document ID can differ.
[PCL-CE scan][pcl-scan] · [Document selection][pcl-json-read]

### Isolation and working directory

Isolation is a per-instance flag in `versions/<f>/AXLauncher/instance.json`. An
absent sidecar or flag means isolated. New instances are isolated. A shared
instance uses `G = R`. PCL-CE's own isolation setting is not consulted.
[PCL-CE isolation][pcl-isolation] · [PCL-CE setting keys][pcl-config-keys]

### Natives

Native files extract to `versions/<f>/<f>-natives`, in both isolation modes.
When that path contains a non-ASCII character, extraction uses a per-instance
directory under the launcher cache, named by an opaque digest of the
instance folder's absolute path. If the launcher cache path is also
non-ASCII, launch fails and names the path. Extracted natives are disposable,
so a moved root extracts again.
[PCL-CE natives][pcl-natives]

### Logging configuration and assets

The `logging.client` file resides at `assets/log_configs/<file.id>`, which the
official launcher and HMCL also use. PCL-CE does not apply this configuration.
Asset indexes and objects use `assets/indexes` and `assets/objects`. The
`virtual` flag uses `assets/virtual/<index>`. The `map_to_resources` flag uses
`G/resources`.
[HMCL logging location][hmcl-default-layout] · [PCL-CE asset placement][pcl-assets]

### Axolotl files in a Minecraft root

| Path | Contents |
| --- | --- |
| `R/AXLauncher/install.lock` | Install and launch coordination for the root. |
| `R/AXLauncher/locks/` | Version edit, game-use, content writer, and native extraction locks. They reside outside version folders because Windows cannot move a directory with an open file inside it. Instances that share `G` use the same content locks. |
| `R/AXLauncher/staging/` | Instance staging on the root's filesystem, outside the version scan. |
| `versions/<f>/AXLauncher/instance.json` | Axolotl's per-instance settings: isolation, heap, playtime, and modpack source. The display name is the folder name. |
| `versions/<f>/AXLauncher/processors-incomplete` | Marker for an unfinished processor pass. |
| `G/AXLauncher/content-cache`, `G/AXLauncher/content-staging` | Content index cache and replacement staging. |

Machine-local Java preferences stay in `settings/javas.json`,
keyed by root ID and folder name. HMCL keeps comparable per-instance data in
`versions/<id>/.hmcl/`.
[HMCL instance metadata][hmcl-layout]

The content cache and replacement staging follow `G`. Shared instances in
one root read the same local inventory and take the same writer lock. Mod
edits require exclusive game-use access to that directory.

### Launch values

`${version_name}` is the folder name. `${library_directory}` and
`${libraries_directory}` both name `R/libraries`. `${game_directory}` is `G`.
`${natives_directory}` is the extraction directory above.

## Creating Minecraft instances

A named instance is a self-contained version folder that does not depend on a
parent version. The writer builds it as follows.

1. Fetch the Mojang document for the base release and verify its SHA-1. When
   the instance name equals the release ID, keep the original bytes.
   Otherwise change only `id`. Write the client JAR as `<f>.jar` in the same
   folder. No `versions/<base>/` folder is created.
2. For a loader, take the loader's own inherited launch document. Remove its
   `releaseTime` and `time`. Merge it into the vanilla document: objects merge
   recursively, arrays append with vanilla entries first, and scalars
   replace. The resulting library order matches inheritance resolution.
3. Concatenate flat `minecraftArguments` values and remove duplicate
   arguments. When an LWJGL 3 library is present, remove LWJGL 2 libraries.
4. Remove `inheritsFrom`, `jar`, and `_comment_`. Set `id` to the folder name
   and `clientVersion` to the base release.
5. Run installer processors from the recipe, with the instance JAR as the
   Minecraft JAR. Write processor tools and outputs under `R/libraries/`.
   Installer processors, data, and tool libraries never enter the document.
6. Edit the document as JSON values. Fields unknown to Axolotl's version model
   are preserved.
7. Stage the folder in `R/AXLauncher/staging/` and publish it into
   `R/versions/` with one atomic rename after every file is ready. Failure or
   cancellation leaves no folder in `R/versions/`. An existing folder with the
   same name is never replaced.

[PCL-CE merge][pcl-merge] · [PCL-CE loader merge][pcl-merge-core] ·
[PCL-CE LWJGL cleanup][pcl-merge-lwjgl] · [PCL-CE install folders][pcl-install-loader] ·
[PCL-CE library publication][pcl-install-merge]

## Base version and loader identification

The base release of a Minecraft instance comes from the first available
source:

1. The root of the `inheritsFrom` chain within the same root.
2. `clientVersion`.
3. The `id` in the client JAR's embedded `version.json`. Newer client JARs
   carry it; older ones do not.
4. Loader library coordinates that encode the game version.

When none applies, the instance can still launch and content filtering by
game version is unavailable. The loader kind and build come from the loader's
own library coordinates, such as `net.fabricmc:fabric-loader`,
`org.quiltmc:quilt-loader`, `net.minecraftforge:forge`, and
`net.neoforged:neoforge`. Forge distributions that split the launch files
may identify the build through `net.minecraftforge:fmlloader`. Forge and
NeoForge builds map to game versions through the existing Maven version rules.

## Rename, removal, and repair

- Rename moves the folder and renames `<f>.json`, `<f>.jar`, and
  `<f>-natives`, then sets `id` and any self-referential `jar` to the new name.
  References to other versions and unknown fields are preserved. The sidecar
  moves with the folder. The Java preference key follows the new name.
- Rename and removal are refused while another version in the same root names
  the instance in `inheritsFrom` or `jar`, and while the instance is running or
  installing.
- Removal recycles the folder when the platform supports it and clears the
  saved Java preference for that root and folder. A failed removal preserves
  the preference.
- Repair reads the local version and checks its files within `R`. For Forge
  and NeoForge it derives expected processor outputs from the installer JAR
  under `R/libraries/`. Without that installer, readiness does not block
  launch on generated outputs, and repair downloads the installer first.
  Readiness names each missing file. Repair writes into the same tree.

[PCL-CE rename][pcl-rename] · [Staged publication][axolotl-staging]

The optional embedded-worker smoke test installs Forge 1.20.1 in an empty
temporary root, removes the patched client JAR, verifies the readiness error,
and repairs the instance in place. Set `AXLAUNCHER_NATIVE_FORGE_SMOKE=1` and
run `node scripts/desktop.ts smoke native_minecraft_forge_install_and_repair`.
The test can use an existing Java 17 executable through
`AXLAUNCHER_FORGE_SMOKE_JAVA`.

## Policy limits

The Minecraft layout reads the game's own formats: version documents, asset
indexes, libraries, and client JARs. It reads and writes `clientVersion`. It
does not read PCL-CE configuration, `.pclignore` markers, HMCL's `.hmcl/`
data, or the official launcher's `launcher_profiles.json`. Converting another
launcher's installed settings or custom launch components belongs to an
independent tool. `DiscoveryError::UnsupportedSchema` applies to an unknown
`.axlprofile` schema.
[Launcher data policy][repo-policy] · [Crate ownership](crates.md) ·
[Modpack formats](modpack.md)

[hmcl-layout]: https://github.com/HMCL-dev/HMCL/blob/7e5c51fa8d27de47cc0f34765a245c1a974e2880/HMCL/src/main/java/org/jackhuang/hmcl/game/HMCLGameRepositoryLayout.java
[hmcl-default-layout]: https://github.com/HMCL-dev/HMCL/blob/7e5c51fa8d27de47cc0f34765a245c1a974e2880/HMCLCore/src/main/java/org/jackhuang/hmcl/game/DefaultGameRepositoryLayout.java#L109-L111
[pcl-isolation]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/McInstance.cs#L102-L157
[pcl-json-read]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/McInstance.cs#L432-L495
[pcl-merge]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageDownload/DownloadUi/MergeJson.cs#L10-L99
[pcl-merge-core]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageDownload/DownloadUi/MergeJsonCore.cs#L28-L63
[pcl-merge-lwjgl]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageDownload/DownloadUi/MergeJsonLwjgl.cs#L5-L44
[pcl-install-loader]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageDownload/DownloadUi/InstallLoader.cs#L15-L40
[pcl-install-merge]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageDownload/DownloadUi/InstallMerge.cs#L10-L50
[pcl-rename]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageInstance/PageInstanceOverall.xaml.cs#L286-L380
[pcl-config-keys]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Core/App/Config.cs#L572-L647
[pcl-scan]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/InstanceList/Scan.cs#L46-L96
[pcl-assets]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/GameAssets/GameAssets.cs#L115-L161
[pcl-natives]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Launch/Natives.cs#L99-L117
[repo-policy]: ../../AGENTS.md
[axolotl-auth-agent]: ../../backend/owners/installation/install/src/auth_agent.rs
[axolotl-paths]: ../../backend/owners/storage/layout/src/paths.rs
[axolotl-game-dir]: ../../backend/owners/storage/layout/src/game_dir.rs
[axolotl-staging]: ../../backend/owners/state/src/profile/staged.rs
