<!-- SPDX-FileCopyrightText: 2026 Axolotl Team -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Native Axolotl and Minecraft instance layouts

This specification covers the two instance layouts Axolotl supports natively.
External behavior was checked against PCL-CE `d530811c8e46` and HMCL
`7e5c51fa8d27`.

Axolotl keeps its own managed layout and also uses `.minecraft` version
folders directly. Each layout keeps its own format. Neither layout is
reshaped to resemble the other, and no layout converts into the other. Code
that does not depend on the format is shared: version parsing and
inheritance, launch rules, file planning, downloads, processors, argument
assembly and process launch. Each layout answers the same path and
publication questions in its own way.

## Official client JSON

The version document usually resides at `versions/<folder>/<folder>.json`.
The Mojang version catalog supplies the document URL and SHA-1. A client JAR
can contain its own `version.json`, which carries `id`, `name`,
`java_version` and `java_component`.
[Client JSON reference][wiki-client] · [Mojang catalog][mojang-catalog] ·
[PCL-CE JAR inspection][pcl-jar-inspection] · [PCL-CE Java metadata][pcl-java]

| Field | Shape and use |
| --- | --- |
| `id` | Version identifier. Keep the actual directory name, document ID, and base game version separately. |
| `type` | String. The catalog uses `release`, `snapshot`, `old_beta`, and `old_alpha`. Mojang also offered separate `unobfuscated` builds. |
| `releaseTime`, `time` | ISO 8601 timestamps. `releaseTime` is the release date. |
| `minimumLauncherVersion` | Integer describing the official launcher's minimum version for the game. |
| `complianceLevel` | Integer used by the official launcher to warn about missing player safety features. Some historical manifests omit it. |
| `mainClass` | Java entry point. |
| `arguments` | Object containing `game`, `jvm`, and in newer releases `default-user-jvm`. |
| `minecraftArguments` | Flat argument string used before structured arguments, which first appeared in `17w43a`. |
| `assetIndex` | Object containing `id`, `sha1`, `size`, `totalSize`, and `url`. `size` is the index document size. `totalSize` describes its assets. |
| `assets` | Index name such as `pre-1.6`, `legacy`, or `30`. Prefer `assetIndex.id` when both fields are present. |
| `downloads` | Object containing some of `client`, `server`, `client_mappings`, `server_mappings`, and historical `windows_server`. Each value contains `sha1`, `size`, and `url`. Client launch uses the client artifact. |
| `javaVersion` | Object containing `majorVersion` and `component`. Components include `jre-legacy` and `java-runtime-alpha` through `java-runtime-epsilon`. The 26.x releases require Java 25. |
| `libraries` | Array of Maven libraries, native archives, and platform rules. |
| `logging.client` | Object containing `argument`, `type`, and `file`. The JVM argument contains a `${path}` placeholder. The type is `log4j2-xml`. The file contains `id`, `sha1`, `size`, and `url`. |

[1.8.9 manifest][mojang-189] · [1.21.11 manifest][mojang-12111] ·
[26.1 manifest][mojang-261] · [Mojang's unobfuscated build instructions][unobfuscated]

| Argument or library field | Shape and use |
| --- | --- |
| `arguments.game[]`, `arguments.jvm[]` | Bare string or an object with `rules` and `value`. The value is a string or array of strings. Preserve argument boundaries. |
| `arguments.default-user-jvm[]` | Defaults for the game's configurable JVM arguments, including heap size and garbage collector options. The 26.1 manifest has a plain `{ "value": [...] }` object and objects with rules. |
| `rules[].action` | `allow` or `disallow`. The last matching rule decides. |
| `rules[].features` | Boolean predicates including `is_demo_user`, `has_custom_resolution`, `has_quick_plays_support`, `is_quick_play_singleplayer`, `is_quick_play_multiplayer`, and `is_quick_play_realms`. |
| `rules[].os` | `name` can be `windows`, `osx`, or `linux`. `arch` is an architecture predicate. Historical `version` is a regular expression. Newer default JVM rules use string bounds `versionRange.min` and `versionRange.max`. |
| `libraries[].name` | Maven coordinate. A classifier can follow the version as a fourth component. |
| `libraries[].downloads.artifact` | Artifact with `path`, `sha1`, `size`, and `url`. The path is relative to `libraries/`. |
| `libraries[].downloads.classifiers` | Map of classifier names to artifact objects with the same fields. A historical native entry uses `natives` to select a key. |
| `libraries[].natives` | Map from platform to classifier name. A classifier can include `${arch}` for the runtime bitness. |
| `libraries[].extract.exclude` | Array of archive path prefixes to skip, typically including `META-INF/`. |
| `libraries[].rules` | Rules selecting a library for the launch platform. |
| `libraries[].url` | Maven repository root used by loaders such as Forge, Fabric, and Quilt. Mojang's documents supply addresses through `downloads`. |

A version can carry both native formats. Historical entries select an archive
through `natives` and `downloads.classifiers`. Modern entries declare ordinary
classifier artifacts such as `:natives-windows` or `:natives-macos-arm64`.
Modern classifier JARs go on the classpath and their native files are also
extracted. Official Windows LWJGL archives keep `windows/x64/`, `windows/x86/`,
and `windows/arm64/` paths whose PE machine types match. Preserve archive
relative paths.
[1.18.2 manifest][mojang-1182] · [22w18a manifest][mojang-22w18a] ·
[1.19-pre1 manifest][mojang-119pre] · [Game format notes][game-format] ·
[Native extraction][axolotl-natives]

The asset index is a separate document with an `objects` map keyed by logical
asset path. Each value contains `hash` and `size`. An index can also declare
`virtual` or `map_to_resources`. Mojang's 1.5.2 index uses `map_to_resources`,
and 1.6.1 uses `virtual`. The index flags select the applicable layout.
[1.5.2 asset index][assets-pre16] · [1.6.1 asset index][assets-legacy] ·
[Asset index model][axolotl-assets]

The `logging.client` configuration is part of the game's Log4Shell
mitigation for releases whose log4j predates 2.10, where
`-Dlog4j2.formatMsgNoLookups=true` has no effect. Both layouts apply it.

## PCL-CE and loader extensions

PCL-CE reads inherited profiles and writes flattened ones. Its object merge
recurses through objects, appends arrays, and replaces scalar values.
[PCL-CE merged profile writer][pcl-merge] · [PCL-CE JSON merge][pcl-json]

| Field or shape | Observed behavior |
| --- | --- |
| `clientVersion` | Base Minecraft version of a flattened document. It can differ from the directory name and document ID. PCL-CE writes and reads it, and the convention is accepted across launchers. Axolotl reads and writes it in the Minecraft layout. [Writer][pcl-core-loader] · [Reader][pcl-instance] |
| `inheritsFrom`, `jar` | A child names a parent in the same version tree. `jar` selects the version directory holding the client JAR. PCL-CE has additional JAR selection paths for old LiteLoader, HMCL, and some Forge and NeoForge profiles. [Inheritance][pcl-inheritance] · [JAR selection][pcl-libraries] |
| `compatibleJavaMajors` | A Java major allowlist that PCL-CE can produce from MultiMC patches. PCL-CE combines the list with its Java range and uses the list's range when the bounds conflict. [Writer][pcl-mmc-java] · [Selection][pcl-java-allowlist] |
| `libraries[].url` and name-only entries | Filesystem paths derive from Maven coordinates. A stated repository root can supply the download URL. [Artifact selection][pcl-libraries] · [Maven path resolver][pcl-maven-path] |
| `libraries[].hint` | The MultiMC reader translates `MMC-hint` to `hint`. `local` skips downloads. Without a declared artifact, the convention can use a JAR in `versions/<instance>/libraries/`. [Input][pcl-mmc-libraries] · [Local library rules][pcl-libraries] · [Download selection][pcl-library-downloads] |
| `patches[]` | HMCL metadata. PCL-CE recognizes the shape when `time` is absent, applies patches with an `id` in ascending `priority` order, assigns the directory name as ID, and removes `inheritsFrom`. A patch with `id` equal to `game` can supply the base `version`. [Patch handling][pcl-inheritance] · [Version identification][pcl-instance] |
| `labymod_data`, `_minecraftVersion` | LabyMod channel and version data, and the upstream selector for isolated libraries. [Assembly][pcl-laby-merge] · [File handling][pcl-laby-files] |
| `type` values `pending` and `fool` | Experimental and April Fools versions. [Experimental classification][pcl-instance] · [April Fools classification][pcl-fool] |
| Numeric strings and permissive JSON | An OptiFine branch emits `minimumLauncherVersion` as integer `18` or string `"21"`. PCL-CE allows trailing commas, comments, case-insensitive keys, and numeric strings for some typed reads. [OptiFine writer][pcl-optifine] · [JSON settings][pcl-json-options] |
| Templates | `${library_directory}` and `${libraries_directory}` both name the libraries directory. `${version_name}` is the folder name. Legacy and modern game arguments can contribute to one command. [Values][pcl-argument-values] · [Assembly][pcl-arguments] |

| Upstream sample | Layout |
| --- | --- |
| Fabric `0.16.14` for `1.20.1` | Inherited child profile with Maven roots and top-level library `md5`, `sha1`, `sha256`, `sha512`, and `size` metadata. [Fabric profile][fabric-profile] |
| Quilt `0.24.0` for `1.20.1` | Inherited child profile with a Quilt entry point and libraries identified by `name` and `url`. [Quilt profile][quilt-profile] |
| Forge `10.13.4.1614` for `1.7.10` | Inline `install_profile.json` with `install` and `versionInfo`. The launch profile includes `inheritsFrom`, explicit `jar`, flat arguments, and library fields including `checksums`, `clientreq`, and `serverreq`. [Forge installer][forge-1710] |
| Forge `14.23.5.2860` for `1.12.2` | Separate `version.json` and `install_profile.json`. The version uses LaunchWrapper and flat arguments. Its primary Forge library has an empty download URL and is embedded in the installer. [Forge installer][forge-1122] |
| Forge `47.4.28` for `1.20.1` and NeoForge `21.1.200` for `1.21.1` | Separate launch description and installer recipe. BootstrapLauncher uses a module path. The recipe includes libraries, data, and client or server processor steps. [Forge installer][forge-1201] · [NeoForge installer][neoforge-1211] |

## Game tree and instance directory

Let `R` be the game tree and `G` the directory where the game writes instance
content. In a `.minecraft` root, `G = R/versions/<instance>` for an isolated
instance and `G = R` for a shared one. Parent versions, libraries, and assets
resolve under `R`. The process starts with `G` as its working directory.
[PCL-CE game folders][pcl-game-folders] · [Launch pipeline][pcl-launch] ·
[Process setup][pcl-process] · [Official installation profiles][wiki-profiles]

| Location | Contents |
| --- | --- |
| `R/versions/` | Version documents and client JARs. |
| `R/libraries/` | Maven libraries, native archives, loader artifacts, and processor outputs. |
| `R/assets/{indexes,objects,virtual,log_configs,skinpacks}` | Indexes, content-addressed objects, `virtual` resources, logging configuration, and skin cache. |
| `runtime/` | Possible Java installation source. Axolotl discovers known official runtime locations. |
| `G/{saves,mods,config,resourcepacks,shaderpacks,screenshots}` | Game and modpack content. World datapacks usually belong under `saves/<world>/datapacks/`. |
| `G/{logs,crash-reports,debug,downloads,server-resource-packs,texturepacks}` | Game output, diagnostics, server-pack caches, and historical texture packs. Mojang moved the server-pack cache to `downloads/` in 1.20.3. |
| `G/resources/` | Flat assets for `map_to_resources`. |
| `G/options.txt`, `servers.dat`, `hotbar.nbt` | Game settings and player files. |
| `R/PCL.ini`, `R/versions/<instance>/PCL/`, `R/labymod-neo/` | PCL-CE data. Axolotl does not read them. |
| `R/launcher_profiles.json`, other `launcher_*.json`, `R/webcache/` | Official launcher data. Axolotl does not read them. |

[Minecraft directory reference][wiki-tree] · [Java discovery paths][axolotl-java-paths] ·
[Asset placement][pcl-assets] · [Mojang 1.20.3 notes][resource-pack-cache]

### Generated client artifacts under libraries

The Mojang client resides in `versions/<base>/<base>.jar`. Forge and NeoForge
install processors generate extra client files under Maven paths in
`R/libraries/`. The Forge 1.20.1 recipe produces
`client-1.20.1-20230612.114412-slim.jar`, `-extra.jar`, and `-srg.jar` under
`net/minecraft/client/1.20.1-20230612.114412/`. Its patched client is
`net/minecraftforge/forge/1.20.1-47.4.28/forge-1.20.1-47.4.28-client.jar`.
NeoForge 21.1.200 generates `net/neoforged/neoforge/21.1.200/neoforge-21.1.200-client.jar`.

Forge FML looks up `srg`, `extra`, Forge `client`, and Forge `universal` from
the Maven tree during startup. The NeoForge production client provider looks
up `srg`, `extra`, and the NeoForge `client` coordinate. These files can be
absent from `libraries[]`. Readiness in both layouts checks the files the
selected loader consumes.
[Forge recipe][forge-1201] · [Forge FML sources][forge-fml] ·
[NeoForge recipe][neoforge-1211] · [NeoForge FML sources][neoforge-fml] ·
[Loader readiness][axolotl-loader-check] · [Processor templates][axolotl-processor-paths]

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
| Install lock | `meta/.install.lock` | `R/.axolotl/install.lock` |
| Unfinished processor marker | `meta/versions/<id>/.processors-incomplete` | `versions/<f>/.axolotl/processors-incomplete` |
| Per-instance settings | In `.axlprofile` | `versions/<f>/.axolotl/instance.json` |
| Content cache and staging | `.axlcache` and `.axl-staging` in the profile | `G/.axolotl/content-cache` and `G/.axolotl/content-staging` |
| Unknown schema | `DiscoveryError::UnsupportedSchema` | A discovery issue for that instance; Axolotl leaves the sidecar unwritten |

The Axolotl layout is defined by its current implementation. Changes for the
Minecraft layout do not alter it.

## Axolotl workspace

The workspace holds Axolotl's managed instances and their shared game tree.
There is exactly one workspace. Its path is persisted in the launcher
settings. Without a setting, it is `.axolotl` under the application data
root, `DataDir::path(DataPath::Root)`. With `AXLAUNCHER_DATA_DIR=<root>`, it is
`<root>/.axolotl`. Changing the setting selects another directory and does not
move files.

| Use | Location |
| --- | --- |
| Managed instances | `<workspace>/profiles` |
| Shared game tree | `<workspace>/meta` |
| Historical native archive cache | `<workspace>/cache/minecraft-natives` |
| Settings, accounts, Java catalog and managed runtimes, shared content database | Application data root |
| Content icons, worker libraries, download diagnostics | Launcher cache, `DataPath::Cache` |
| Third-party authentication agent | `DataPath::Cache/authlib-injector/` |
| Task scratch | Platform temporary directory |

The launcher cache is the platform cache directory in ordinary startup and
`<root>/caches` under `AXLAUNCHER_DATA_DIR`. Worker libraries need executable
mappings, so they stay in the launcher cache.
[Path resolution][axolotl-paths] · [Filesystem path policy](filesystem-paths.md) ·
[Game tree paths][axolotl-game-dir] · [Authentication agent][axolotl-auth-agent]

## Minecraft roots

A Minecraft root is a registered `.minecraft`-format directory. The launcher
settings store each registration with a stable ID and an absolute path. A
root can start empty; installation creates `versions/`, `libraries/`, and
`assets/` in it.

- Roots must not contain each other, the workspace, or its `meta/`.
- The workspace must not be inside a registered root.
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

The document is `<f>.json`. When it is absent and the folder contains exactly
one JSON file, that file is the document. In that case the folder name and the
document ID can differ.
[PCL-CE scan][pcl-scan] · [Document selection][pcl-json-read]

### Isolation and working directory

Isolation is a per-instance flag in `versions/<f>/.axolotl/instance.json`. An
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
| `R/.axolotl/install.lock` | Install and launch coordination for the root. |
| `R/.axolotl/locks/` | Version edit, game-use, content writer, and native extraction locks. They reside outside version folders because Windows cannot move a directory with an open file inside it. Instances that share `G` use the same content locks. |
| `R/.axolotl/staging/` | Instance staging on the root's filesystem, outside the version scan. |
| `versions/<f>/.axolotl/instance.json` | Axolotl's per-instance settings: isolation, heap, playtime, and modpack source. The display name is the folder name. |
| `versions/<f>/.axolotl/processors-incomplete` | Marker for an unfinished processor pass. |
| `G/.axolotl/content-cache`, `G/.axolotl/content-staging` | Content index cache and replacement staging. |

Machine-local Java preferences stay in the application data Java catalog,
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
7. Stage the folder in `R/.axolotl/staging/` and publish it into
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
  `<f>-natives`, then sets `id` to the new name. Unknown document fields are
  preserved. The sidecar moves with the folder. The Java preference key
  follows the new name.
- Rename and removal are refused while another version in the same root names
  the instance in `inheritsFrom` or `jar`, and while the instance is running or
  installing.
- Removal recycles the folder when the platform supports it.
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

[wiki-client]: https://minecraft.wiki/w/Client.json?oldid=3902104
[wiki-tree]: https://minecraft.wiki/w/.minecraft?oldid=3870635
[wiki-profiles]: https://minecraft.wiki/w/Launcher_profiles.json?oldid=3783458
[mojang-catalog]: https://piston-meta.mojang.com/mc/game/version_manifest_v2.json
[mojang-189]: https://piston-meta.mojang.com/v1/packages/d546f1707a3f2b7d034eece5ea2e311eda875787/1.8.9.json
[mojang-1182]: https://piston-meta.mojang.com/v1/packages/1a561f13f2d007d968f01636e726bbb5aabbf01f/1.18.2.json
[mojang-22w18a]: https://piston-meta.mojang.com/v1/packages/624f83d78d88957ee56236848e788105458f5298/22w18a.json
[mojang-119pre]: https://piston-meta.mojang.com/v1/packages/b86d6384f3e09c0bc686a257046944fe643e202a/1.19-pre1.json
[mojang-12111]: https://piston-meta.mojang.com/v1/packages/956b9b8bbce1d125e058b3f9a813f3fd448f1793/1.21.11.json
[mojang-261]: https://piston-meta.mojang.com/v1/packages/b8f6498ca1d64b8bdec8f9fa2c639b910121e574/26.1.json
[assets-pre16]: https://launchermeta.mojang.com/v1/packages/3d8e55480977e32acd9844e545177e69a52f594b/pre-1.6.json
[assets-legacy]: https://launchermeta.mojang.com/v1/packages/770572e819335b6c0a053f8378ad88eda189fc14/legacy.json
[unobfuscated]: https://feedback.minecraft.net/hc/en-us/articles/41225261004941-Minecraft-Java-Edition-Snapshot-25w45a
[resource-pack-cache]: https://feedback.minecraft.net/hc/en-us/articles/21968446892173-Minecraft-Java-Edition-1-20-3
[fabric-profile]: https://meta.fabricmc.net/v2/versions/loader/1.20.1/0.16.14/profile/json
[quilt-profile]: https://meta.quiltmc.org/v3/versions/loader/1.20.1/0.24.0/profile/json
[forge-1710]: https://maven.minecraftforge.net/net/minecraftforge/forge/1.7.10-10.13.4.1614-1.7.10/forge-1.7.10-10.13.4.1614-1.7.10-installer.jar
[forge-1122]: https://maven.minecraftforge.net/net/minecraftforge/forge/1.12.2-14.23.5.2860/forge-1.12.2-14.23.5.2860-installer.jar
[forge-1201]: https://maven.minecraftforge.net/net/minecraftforge/forge/1.20.1-47.4.28/forge-1.20.1-47.4.28-installer.jar
[forge-fml]: https://maven.minecraftforge.net/net/minecraftforge/fmlloader/1.20.1-47.4.28/fmlloader-1.20.1-47.4.28-sources.jar
[neoforge-1211]: https://maven.neoforged.net/releases/net/neoforged/neoforge/21.1.200/neoforge-21.1.200-installer.jar
[neoforge-fml]: https://maven.neoforged.net/releases/net/neoforged/fancymodloader/loader/4.0.41/loader-4.0.41-sources.jar
[hmcl-layout]: https://github.com/HMCL-dev/HMCL/blob/7e5c51fa8d27de47cc0f34765a245c1a974e2880/HMCL/src/main/java/org/jackhuang/hmcl/game/HMCLGameRepositoryLayout.java
[hmcl-default-layout]: https://github.com/HMCL-dev/HMCL/blob/7e5c51fa8d27de47cc0f34765a245c1a974e2880/HMCLCore/src/main/java/org/jackhuang/hmcl/game/DefaultGameRepositoryLayout.java#L109-L111
[pcl-isolation]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/McInstance.cs#L102-L157
[pcl-instance]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/McInstance.cs#L205-L290
[pcl-inheritance]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/McInstance.cs#L499-L611
[pcl-json-read]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/McInstance.cs#L432-L495
[pcl-jar-inspection]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/McInstance.cs#L625-L670
[pcl-fool]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/McInstance.cs#L854-L884
[pcl-java]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Launch/Java.cs#L75-L91
[pcl-java-allowlist]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Launch/Java.cs#L264-L305
[pcl-merge]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageDownload/DownloadUi/MergeJson.cs#L10-L99
[pcl-merge-core]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageDownload/DownloadUi/MergeJsonCore.cs#L28-L63
[pcl-merge-lwjgl]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageDownload/DownloadUi/MergeJsonLwjgl.cs#L5-L44
[pcl-install-loader]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageDownload/DownloadUi/InstallLoader.cs#L15-L40
[pcl-install-merge]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageDownload/DownloadUi/InstallMerge.cs#L10-L50
[pcl-rename]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageInstance/PageInstanceOverall.xaml.cs#L286-L380
[pcl-core-loader]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageDownload/DownloadUi/CoreLoader.cs#L140-L156
[pcl-optifine]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageDownload/DownloadUi/OptiFineInstall.cs#L341-L369
[pcl-laby-merge]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/Plain%20Craft%20Launcher%202/Pages/PageDownload/DownloadUi/MergeJsonLabyMod.cs#L26-L62
[pcl-json]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Core/Utils/JsonCompat.cs#L142-L168
[pcl-json-options]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Core/Utils/JsonCompat.cs#L14-L63
[pcl-config-keys]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Core/App/Config.cs#L572-L647
[pcl-libraries]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/Library/Core.cs#L97-L255
[pcl-library-downloads]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/Library/Net.cs#L224-L243
[pcl-maven-path]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/Library/Resolve.cs#L12-L54
[pcl-laby-files]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/Library/Net.cs#L140-L200
[pcl-mmc-libraries]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Modpack/MultiMC.cs#L276-L294
[pcl-mmc-java]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Modpack/MultiMC.cs#L314-L357
[pcl-argument-values]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Launch/ArgumentsGame.cs#L126-L205
[pcl-arguments]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Launch/Arguments.cs#L231-L285
[pcl-game-folders]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/GameFolders/GameFolders.cs#L42-L174
[pcl-scan]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/InstanceList/Scan.cs#L46-L96
[pcl-assets]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Minecraft/GameAssets/GameAssets.cs#L115-L161
[pcl-natives]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Launch/Natives.cs#L99-L117
[pcl-launch]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Launch/Core.cs#L436-L543
[pcl-process]: https://github.com/PCL-Community/PCL-CE/blob/d530811c8e464d631e8d159e76c8f78d238812a9/PCL.Launcher.Core/Launch/Run.cs#L435-L457
[repo-policy]: ../../AGENTS.md
[game-format]: ../../docs/game-format-changes.md
[axolotl-assets]: ../../apps/core/minecraft/install/src/assets.rs
[axolotl-loader-check]: ../../apps/core/minecraft/install/src/loader.rs
[axolotl-auth-agent]: ../../apps/core/minecraft/install/src/auth_agent.rs
[axolotl-natives]: ../../apps/core/minecraft/launch/src/natives.rs
[axolotl-paths]: ../../apps/core/storage/layout/src/paths.rs
[axolotl-game-dir]: ../../apps/core/storage/layout/src/game_dir.rs
[axolotl-java-paths]: ../../apps/core/storage/src/java_paths.rs
[axolotl-staging]: ../../apps/core/state/src/profile/staged.rs
[axolotl-processor-paths]: ../../apps/core/minecraft/install/src/processors/templates.rs
