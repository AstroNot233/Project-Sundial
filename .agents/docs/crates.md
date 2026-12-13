<!-- SPDX-FileCopyrightText: 2026 Axolotl Team -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Crate ownership and resource access

Use this contract when adding a dependency, an I/O operation or a public API.
The access rules apply to production code. Tests may create fixtures, inject
doubles and instantiate concrete providers to verify their SPI contracts.

## Resource owners

| Resource | Direct access belongs to | Entry point for callers |
| --- | --- | --- |
| HTTP and DNS | `network` owns HTTP clients, DNS routing, the OAuth loopback listener and transport error classification. | Inject `network_spi::Network` for metadata and transfers or `network_spi::auth::AuthNetwork` for credential-bearing exchanges. Core's `DesktopModrinth` calls the catalog client in `content_catalog`, which owns Network's bounded metadata client and reads HTTP rate-limit headers. |
| Launcher data paths, blob storage and atomic writes | `storage` resolves Installed, Portable and Isolated roots, and owns `DataDir`, `GameDir`, `RootedStorage`, `launcher_executable` and `write_atomic`. | Use the [filesystem policy](filesystem-paths.md) and the storage path APIs rather than discovering or constructing managed locations. Use `Storage` for blobs and `write_atomic` for owned documents. |
| Launcher accounts, Minecraft accounts and system credentials | `accounts` owns the device-user hierarchy, Microsoft and Yggdrasil authentication, and session refresh. `storage` owns the device-user digest and platform credential store. | Use `core::desktop::accounts::DesktopAccounts`. The worker receives the data directory, derives its own device-user scope, and returns only that scope's launcher summaries and selected launcher's Minecraft accounts, without credential references. |
| Settings, locations, instance manifests and local resources | `state` owns settings, `locations.json`, `.axlprofile` creation and discovery, install status, runtime selections and local resource listing. State owns the file rules for enabling, disabling, removing and replacing individual mods under a storage writer lock. State checks Axolotl profile identity and the Minecraft instances crate checks native instance identity. | Use the injected `SettingsClient` from `core::desktop::settings` for asynchronous settings commands, including workspace and Minecraft-root registration. The scheduler finalizer validates root changes inside the `locations.json` writer lock. Desktop callers use `core::desktop::instances` for creation, staged publication and removal, `core::desktop::instance_settings` for heap and name edits, and `core::desktop::java` for per-instance Java preferences. Core sequences the owning State writes and observes successful commits. Use `profile::discover` for instance discovery and `profile::scan_resources` or `profile::scan_kind` for local entries with modification times when available. Use `profile::toggle_state` for suffix-derived state and the corresponding path. Use `profile::mark_installed` or `profile::mark_failed` for install outcomes. Standalone tools can use State directly. `StateStore` serves the separate ID-based `InstanceRecord` API. |
| File downloads | `download_engine` schedules connections and ranges, manages shared bandwidth and buffers, tries alternate sources and verifies files before promotion. | Inject `download_spi::FileDownloader`. The desktop client uses Core's download thread through the [download task control plane](downloads.md); the standalone converter explicitly injects `download_engine::Direct`. |
| Installation files and asset indexes | `install` plans missing files, exposes the game catalog and local readiness, and prepares the pinned third-party authentication agent. `install_runtime` performs game-file preparation, loader placement and managed Java provisioning. It acquires loader installers and Java objects through the injected `FileDownloader`. | Desktop callers use `desktop::installation`; the standalone converter injects its `Network` and `FileDownloader` directly into `install_runtime` under the storage lock. `auth_agent::prepare` remains on the host. |
| Embedded service libraries and processes | `worker` owns native loading, process and request lifetimes, and the local wire protocol. `storage` owns the scratch layout. | Host shells embed the worker artifacts and dispatch worker mode before GPUI. Desktop clients share the same process manager and never link to the implementations. |
| Seed map queries and world interpretation | `seed_map` owns Java seed and version rules, structure assets and loot interpretation, and Minecraft world import. The worker host runs Cubiomes in its embedded process. State owns the seed history document. | Desktop callers use `core::desktop::seed_map` for queries and `core::desktop::seed_history` for history. Both use the resolved data root. The seed map owner uses the worker and storage APIs directly. |
| Public Modrinth API | `content_catalog::modrinth` owns the fixed public routes and typed response decoding. The shared operations and value types live in `spi::modrinth`. | Use `core::desktop::discovery` for catalog lookups and `core::desktop::content` for instance content. Core's `DesktopModrinth` forwards validated operations to the in-process catalog and honors its cooldown. |
| CurseForge catalog | `content_catalog::curseforge` owns the fixed API routes, query validation and batch policy. `network::auth` sends bounded authenticated requests. | Use `core::desktop::curseforge::DesktopCurseForge` for project and file metadata. The desktop adapter supplies the modpack planner's `ModpackCatalog` port through the same public lookup methods. |
| Instance content cache and local file identification | `content_index` owns the inventory cache format, synchronization planning and file hashing for instance content. `mod_metadata` supplies pure SHA-1, SHA-512 and CurseForge-compatible MurmurHash2 functions, and reads loader manifests from caller-provided JAR bytes. | Core uses `state::profile::scan_kind` for inventory and the index for file synchronization. `instance_content` uses the index for hashes and cached metadata. The desktop instance supplies the cache location. `content_index` uses `storage` for atomic publication and `mod_metadata` for digest algorithms. The desktop workflow rechecks the owning instance under the content writer lock before saving the index. Crash analysis reads selected local mod manifests through `mod_metadata`. |
| Instance content workflows | `instance_content` owns identification, update candidate and author rules, the content read model, resolution batching and version planning. It accesses catalogs and icons through injected ports. | Core's event-scoped content service supplies the ports over `DesktopModrinth`, `DesktopCurseForge` and `content_catalog::images`, runs remote work on a dedicated thread, sequences State inventory and writes, and publishes lifecycle events. |
| CurseForge application secret | `core::secrets` resolves the launcher's `.env*`, process environment and optional build-time default. | Application wiring injects a typed key into the catalog for requests to `api.curseforge.com`. File downloads use the public CurseForge CDNs. Use `storage::sanitize_child_environment` for subprocess commands so they cannot inherit the runtime key. |
| Mod loader metadata services | `loader` lists versions and resolves profiles or installer locations through an injected `Network`. It reads downloaded installer bytes. | `loader::provider` supplies the `ModLoader` implementation. `install_runtime` downloads installers using their published SHA-1 when available and places the resulting profile. |
| Minecraft version naming | `mc_version` classifies Mojang catalog entries and matches the Maven versions published for each Forge or NeoForge game line. It has no I/O. | Call `core::mc_version::classify_java` for catalog classification. The loader uses `MavenTarget` for listings and pinned Maven coordinates. `is_path_safe_version` validates pins used in profile URLs. Standalone tools may explicitly wrap `BuiltinJavaVersionParser` with the SPI fallback; the launcher installs no fallback parser. |
| Native Minecraft instances | `minecraft_instances` validates registered roots, reads instances in the version tree, identifies games and loaders, and owns staged publication, native folder edits, content locations and the sidecar schema. State stores root registrations. | Core combines native discovery with State's profiles through `desktop::instance_model`. Desktop services dispatch native installation, edits and content access to the owning crate. The instances crate uses Storage for paths, Launch for version documents and inheritance, and the Maven rules in `mc_version` for Forge and NeoForge identification. |
| Game windows | `game_window` owns enumeration and close requests for game-owned top-level windows. | Call through the launch watchdog. |
| Game version documents, classpath, JARs and natives | `launch` reads version files and JARs, evaluates launch rules and extracts natives. | Use `flow::launch` for prepared installations. Installation planning reuses `version::Version`, the library model and `rules::Target` to decide what to download. |
| Run diagnostics and exported bundles | `crash_analysis` parses bounded run evidence, matches attributed rules, and redacts diagnostic text. `launch` collects only the current run's artifacts and writes ZIP bundles. `core::desktop::diagnostics` retains recent reports and exports them. | Use Core's desktop diagnostics facade. Analysis runs on the launch worker after an abnormal termination. |
| Log sharing service | `log_share` owns fixed LogShare routes, request validation and response decoding. `network::auth` sends the requests. | Call through `core::desktop::log_share`, which prepares redacted previews and holds upload history in memory for the current session. |
| Installation processors | `install_runtime` starts and waits for Java processors in a `launch::contained::ContainedChild`, which stops the whole process tree on exit, cancellation or drop. | Core holds the storage-owned game and workspace locks for the whole in-process installation, so no processor tree or download outlives them. Storage records unfinished processor passes per resolved version; local launch readiness rejects them. |
| Java runtimes and game processes | `java_discovery` enumerates system-wide candidates from storage's roots and registry results. `launch` validates paths, selects Java and provides `ProcessLauncher`. `state` owns the Java catalog. | Use `core::desktop::java` to list or discover runtimes. Resolve a runtime through `Java::executable`. Pass the prepared `LaunchCommand` to `Launcher::launch`. |
| Event output | Core's desktop lifecycle implements the `spi::Telemetry` event sink. | Recording remains behind `Telemetry::record(Event)`. Command metrics belong to `observability`. |
| Structured logs, spans, metrics, hooks and file logging | `observability` owns the shared vocabulary, secret-redaction wrappers, process-local metric registry and the thin file-logging engine: a bounded writer thread, functional-module routing, local-date file slicing, capability-handle filesystem access and a retention cleaner. | Use `axlauncher_observability` directly. Network and worker crates may record the same metrics; event dispatch still belongs to `event` and Core. The file sink and cleaner accept a caller-supplied `&Path`/`PathBuf` log root, so **there is no `axlauncher_observability -> axlauncher_storage_layout` dependency edge**; callers pass `DataPath::Logs`. |
| In-process lifecycle dispatch | `event` owns typed envelopes, scoped queues, runtime callbacks and dispatch diagnostics. Core owns the desktop event context and is the only production publisher. | Use `core::desktop::events` for application composition and `core::event` for scoped registrations. There is no compile-time registration inventory. Core's `spi::Telemetry` adapter remains the output sink. |
| Scheduler library family | `axlauncher_scheduler` owns the frontend-facing `FrontendScheduler`, `Reply`, `UiKey` and `SchedulerError`; `axlauncher_scheduler_backend` owns the backend `BackendScheduler`, lanes, `Pipeline`, `Command`, `Handler` and `Finalizer`. Both are pure libraries at `shared/scheduler` and `shared/scheduler-backend`. | Use the frontend package from UI code and the backend package from `axlauncher_core`. The frontend package exposes no backend type, so a UI build cannot name a queue, handler, finalizer or pipeline. Neither package owns state or publishes events. Use a `Pipeline` only for staged commands with real preparation (content operations, modpacks, settings). An instance tree edit or Java catalog change uses `DesktopEvents::commit` to hold its scope lane until the blocking write and reserved terminal delivery finish. Read-only queries can time out or stop when their reply is dropped. |
| Desktop UI and startup environment | `ui` directly depends on gpui-kit. `frontend` wires the window, displays the active paths, and owns panel-scoped event subscriptions. | Frontend code imports components through `axlauncher_ui`, calls system APIs through `core`, and keeps each panel's event handles in its `PanelSubscriptions` owner. |
| Selected modpack archives | `modpack` reads the user-selected archive and interprets the manifest and payload, including portable MultiMC instance exports with standard game components, and writes a Modrinth or CurseForge archive from already classified files. | Use `core::desktop::modpacks::ModpackClient` for asynchronous inspection, installation, resume and export. Core plans with a catalog capability, acquires and verifies files in private staging, and promotes a workspace profile or native Minecraft version through the owning API during pipeline finalization. |

Frontend code must use `core::desktop` for storage operations. Each layout's
owner handles its own instance discovery and manifest access.

Storage owns workspace relocation, including copying, verification, publication
and removal of the old tree. State persists the active workspace and pending
change in `locations.json`. Core orchestrates the move or switch before
instance discovery and coordinates Java path updates and cleanup. The frontend
displays settings status, progress and recovery actions through Core's desktop
APIs.

The instrumented boundaries, event types, log fields, metrics and deliberate
omissions are listed in the [observability coverage matrix](../../docs/observability.md).

Use `core::desktop` for the workflows that span several owners: profile version
catalogs, game installation and launch. It wires providers, applies settings,
and sequences the owner calls, but does not implement loader protocols, file
preparation, profile writes, or process execution. GPUI workers and channels,
progress redraw throttling, and view state stay in `frontend`.

New instances are published after game installation succeeds. A launch checks
local readiness before spawning and reuses the desktop installation service to
prepare missing files in the owning game tree.

State persists the Java catalog in `settings/javas.json`, with per-major
preferences and machine-local preferences keyed by portable profile ID. Managed
Java runtimes live at `<workspace>/meta/runtimes`. Portable startup rebases moved
paths after verifying the runtime major version. Launch and installation check the
listed executables before use. The desktop Java catalog requests the discovery
worker explicitly or at application startup if the saved list is empty. The
worker only returns candidate paths. Core merges them with configured and
managed candidates through `SystemJava` after the scan succeeds. Listed
entries have the same operations regardless of how they were added. Storage
resolves discovery roots, Windows registry locations and the catalog paths.
Installation registers the specific runtime it provisions for Minecraft. Every
managed-runtime selection requires its completion record. Installers wait
asynchronously for the per-runtime writer lock and withdraw a damaged runtime's
record before repairing it.

Adding the first runtimes for a major or removing its preferred entry selects
and saves a preference. The selection favors host architecture, then standalone
or launcher-managed runtimes over runtimes declared by an enclosing application's
`product-info.json`. It compares releases and builds within each priority group.
Launch can fall back to another available listed runtime without changing the
saved preference.

On Windows, exploratory discovery follows PCL-CE's bounded breadth-first
search from fixed drives, Program Files and user directories. Registry and
Minecraft runtime locations supply additional candidates. Windows executable
lookup covers the working directory and PATH without starting a subprocess.
Automatic discovery excludes `WpSystem` and PCL-CE's excluded directories
before or after resolving a path. Explicit registrations retain their own
validation.

## Download protocol behavior

File transfers use HTTP/1.1 by default, including range requests. HTTP/2 is
available through an explicit download policy. Metadata negotiates HTTP normally.
Minecraft asset objects negotiate HTTP. Their request quota caps them at 256
concurrent transfers within the shared host and global quotas. The asset queue keeps more jobs ready so retries
can wait without occupying a request slot, and it starts the largest objects
first. Objects up to 64 KiB with a known length and one SHA-1 use the shared
buffer budget, verify before staging, and promote atomically. Without a speed
cap, such an object that has not arrived two seconds after admission gets one
duplicate request, within a global limit of 32, and the first verified copy
wins. Each admitted attempt fails as retryable after eight seconds. Larger
objects from the original source use ranged transfers and the same weighted
connection shares as HTTP/1.1 files, so the last large objects of a batch split
across free connections. Assets from a mirror source stay whole-object
transfers, one request per attempt, because mirror rate limits count each
request for an object.
Negotiated and HTTP/2 file transfers rotate across eight independent connection
pools. Each pool lets one request per origin establish its connection before
the rest of a burst, uses 16 MiB connection and 4 MiB stream windows, and closes
a connection that misses a keepalive ping for five seconds.
Modpack payloads and other transfers alternate new connection admissions when
both are ready. Either queue may use the full shared limit on its own.
Ranged transfers start with one range covering the entire file. The threshold
is 32 KiB for files with a weighted share and 4 MiB for other HTTP/2 or
negotiated transfers.
Only standalone jobs probe for an unknown size. When files compete for
connections, the scheduler reserves one connection per admitted file and
allocates spare capacity by remaining bytes. When a file can open another
connection, it splits the range with the longest estimated time left. The cut
is proportional to the measured rates. Both parts keep at least 512 KiB by
default, or two seconds of work at the original connection's measured rate,
whichever is larger.
A ranged transfer uses a strong ETag with `If-Range`, or a trusted whole-file
digest. A range retry covers only the unwritten portion up to the segment's
current end. It validates the returned interval, total and any established ETag.
A conditional partial response may omit its ETag.
Without a trusted whole-file digest, the effective resource must also remain
the same across requests. Unsupported or inconsistent ranges
trigger a whole-file transfer from a clean stage. Whole-file transfers read
to EOF and check the manifest digest, or the expected size when only size is
supplied, before atomically publishing the staging file. A verification
mismatch allows one clean whole-file retry per source within the shared
request budget, after trying ready alternate sources.

CurseForge file downloads add the other approved ForgeCDN hosts as sources.
If the edge returns a 404 for a byte range, the transport makes a plain GET
to discover a redirect and requests the original range from the approved target.

Each file has three recovery requests per source across probes, ranges and
whole-file transfers. A recovery uses its budget when dispatched. New split
tails use no recovery budget. Adjacent
failed intervals can share one recovery request after backoff. HTTP 429 and
503 with `Retry-After` cool down the submitted origin across jobs. HTTP 429
without a usable hint uses a short local cooldown. The engine tries ready
alternate sources and can resume a paused source from its own staging file.
Jittered exponential backoff uses the Tokio time driver and budgets up to
30 seconds of scheduled wait per file. Paused requests release connection
capacity while retaining their written prefixes.
The shared engine defaults to
256 connections globally and 16 per file. The desktop setting controls how
many files may be queued at once.

The `use_doh` setting, on by default, selects name resolution. The host applies
it with the transfer limits and attaches it to each download, installation and
account worker request; turning it off sends every lookup to the operating
system resolver. With DoH, direct lookups race weighted upstreams, with two
active per address family. Concurrent lookups for one name share a single
query, and answers stay cached for at least 60 seconds. If neither family
resolves within the DoH budget, the operating system resolves the name. Single-label hosts and local DNS suffixes use the system
resolver directly. Applications can supply more suffixes through `DohConfig`.
The transport handles IP literals and proxy requests without a DNS-over-HTTPS
lookup for the destination.
Project description images use the system resolver so their external hosts follow
the user's network routing. Their desktop service shares an HTTP connection pool
and runtime, with up to eight active requests and a 15-second deadline covering
queueing and transfer.

## Workspace inventory

| Cargo package | Source | Owns |
| --- | --- | --- |
| `axlauncher_domain` | [domain](../../backend/contracts/domain/src/lib.rs) | Shared domain values such as the stable `Id`. Keep these free of I/O. |
| `axlauncher_spi` | [spi](../../backend/contracts/spi/src/lib.rs) | Launcher provider contracts for credentials, storage, content, loaders, version naming, Java, process launch and telemetry. |
| `axlauncher_install_marker` | [install_marker](../../backend/contracts/install_marker/src/lib.rs) | The `.axolotl-install.json` wire contract shared with the Axolotl installer: the document and its schema version, the 4096-byte read cap, the macOS bundle path rule, the channel and installer-kind token rules, and the Linux launcher-executable rule. The installer uses the contract independently of desktop startup and owns publication. |
| `axlauncher_network_spi` | [network SPI](../../backend/contracts/network_spi/src/lib.rs) | Buffered network requests, incremental HTTP transfers and authenticated HTTP exchanges. This crate has no workspace dependencies. |
| `axlauncher_download_spi` | [download SPI](../../backend/contracts/download_spi/src/lib.rs) | Integrity-checked file and batch downloads. Uses network SPI for the transfer protocol. |
| `axlauncher_content_index` | [content_index](../../backend/owners/content/content_index/src/lib.rs) | Per-instance file cache, streaming hashes and the shared SQLite cache for remote content metadata. |
| `axlauncher_content_names` | [content_names](../../backend/owners/content/content_names/src/lib.rs) | Bilingual names and one-to-one project pairs in a read-only bundled SQLite index. |
| `axlauncher_instance_content` | [instance_content](../../backend/owners/content/instance_content/src/lib.rs) | Instance content identification, update checks and read models over the content index and injected catalogs. |
| `axlauncher_content_catalog` | [content_catalog](../../backend/owners/content/catalog/src/lib.rs) | Remote Modrinth and CurseForge lookups using Network transport and shared SPI types. Core wires the CurseForge client and the anonymous Modrinth client. |
| `axlauncher_loader` | [loader](../../backend/owners/installation/loader/src/lib.rs) | `ModLoader` providers that list versions and resolve profiles, currently Fabric, Legacy Fabric, Quilt, Forge and NeoForge. |
| `axlauncher_mc_version` | [mc_version](../../backend/owners/minecraft/version/src/lib.rs) | Pure version classification, build matching and ordering. It does not read foreign launcher data or decide how to install or launch a version. |
| `axlauncher_minecraft_instances` | [instances](../../backend/owners/minecraft_instances/src/lib.rs) | Native root validation, discovery and Axolotl sidecars for Minecraft instances. |
| `axlauncher_mod_metadata` | [mod_metadata](../../backend/owners/content/mod_metadata/src/lib.rs) | Mod loader types and pure processing of local mod bytes, including file digests, fingerprints and manifest parsing. Game launch rules belong to launch. |
| `axlauncher_crash_analysis` | [crash_analysis](../../backend/owners/crash_analysis/src/lib.rs) | Bounded parsing, local crash rules, evidence resolution and diagnostic redaction with no I/O. |
| `axlauncher_log_share` | [log_share](../../backend/owners/log_share/src/lib.rs) | Validated LogShare request and response models over the authenticated network SPI. |
| `axlauncher_observability` | [observability](../../backend/owners/observability/src/lib.rs) | Structured logs, trace context and spans, counters/gauges/histograms, secret redaction, lifecycle hooks and the process-local file sink plus retention cleaner for caller-supplied log roots. Low-level systems may use it without taking ownership of another resource. Core's desktop lifecycle adapts diagnostic records to `spi::Telemetry`. |
| `axlauncher_event` | [event](../../backend/event/src/lib.rs) | In-process lifecycle dispatch with runtime-only scoped registration and no workspace dependencies. Application composition belongs to Core. |
| `axlauncher_network` | [network](../../backend/owners/network/src/lib.rs) | HTTP transport, retry classification and the shared download digest check. |
| `axlauncher_storage` | [storage](../../backend/owners/storage/src/lib.rs) | Public storage entry point, filesystem primitives, platform credentials and host discovery. Document owners define schemas. |
| `axlauncher_storage_layout` | [layout](../../backend/owners/storage/layout/src/lib.rs) | Storage-private implementation of directories, managed file locations and locks. Only storage may depend on it. |
| `axlauncher_state` | [state](../../backend/owners/state/src/lib.rs) | Launcher settings and instance persistence, plus the in-memory `StateStore` implementation. |
| `axlauncher_accounts` | [accounts](../../backend/workers/accounts/src/lib.rs) | The account document, authentication and credential lifecycle. |
| `axlauncher_download_engine` | [download_engine](../../backend/owners/download_engine/src/lib.rs) | Execution and progress reporting for file downloads. |
| `axlauncher_java_discovery` | [java_discovery](../../backend/owners/java_discovery/src/lib.rs) | Read-only system Java candidate enumeration that Core runs on a blocking thread. |
| `axlauncher_worker` | [worker](../../backend/workers/host/src/lib.rs) | Verified native loading, request framing, and shared process lifetime. |
| `axlauncher_seed_map` | [seed_map](../../backend/owners/minecraft/seed_map/src/lib.rs) | Java Edition seed map queries over the embedded worker, structure interpretation, and Minecraft world import. Core binds these operations to the desktop data root. |
| `axlauncher_install` | [install](../../backend/owners/installation/install/src/lib.rs) | Game catalogs, shared install models, file plans, local readiness and authentication agent preparation. |
| `axlauncher_install_runtime` | [installation](../../backend/owners/installation/install_runtime/src/lib.rs) | Game file preparation, loader installer download and placement, Java provisioning and processor execution. Core runs `session::install` in process with its stage downloader; the crate does not link the download engine. |
| `axlauncher_game_window` | [game_window](../../backend/owners/game_window/src/lib.rs) | Native game-window enumeration and close requests used by launch. |
| `axlauncher_launch` | [launch](../../backend/owners/launch/src/lib.rs) | Building and executing a command from prepared files. JAR extraction uses the crate-local `NativeReader` interface. |
| `axlauncher_core` | [core](../../backend/core/src/lib.rs) | Typed desktop facades and the host bootstrap port. Delegates operations to owners without re-exporting their crates. |
| `axlauncher_host` | [host](../../host/entry/src/lib.rs) | Process bootstrap for platform shells; starts Core and the frontend and takes embedded worker images directly from `axlauncher_worker`. |
| `axlauncher_ui` | [ui](../../frontend/ui/src/lib.rs) | Palette, theme installation, shared interface locale and file picker, and component re-exports. |
| `axlauncher_content_render` | [content-render](../../frontend/content-render/src/lib.rs) | UI library for native Markdown and HTML rendering, with shared link and image handling. It uses `axlauncher_ui` for rendering and an injected asynchronous image transport. Callers can supply a document base URL. Each document owns up to 128 image requests, charges its 128 MiB pixel budget during decoding, and releases its image assets on destruction. The library bounds concurrent loads and decodes. HTTP access stays with `network`. |
| `axlauncher_frontend` | [frontend](../../frontend/app/src/lib.rs) | Root view, interaction state, windows and UI task lifecycle. It mounts the Lab view and passes the active data root when the route opens. |
| `axlauncher_lab` | [Lab](../../frontend/lab/src/lib.rs) | Tool selection, the seed map view, and map-specific UI state. It uses the desktop seed map facade, the shared translation catalogs and the UI crate's locale and file picker. |
| `axlauncher_modpack` | [modpack](../../backend/owners/modpack/src/lib.rs) | Pure readers for modpack distribution inputs, plus file selection and override planning. It uses provider contracts and pure pack types from domain. Core owns acquisition, staging and publication. |
| `axlauncher_mmc_convert` | [mmc-convert](../../tools/mmc-convert/src/main.rs) | Standalone conversion of selected MultiMC exports into native, isolated profiles. It uses the archive reader and backend owners directly, without Core, the desktop scheduler or the event bus. |
| `axlauncher_platform_windows` | [Windows](../../host/windows/src/main.rs) | Windows executable shell. Embeds the account worker image and delegates to `axlauncher_host::run`. |
| `axlauncher_platform_linux` | [Linux](../../host/linux/src/main.rs) | Linux executable shell. Embeds the account worker image and delegates to `axlauncher_host::run`. |
| `axlauncher_platform_macos` | [macOS](../../host/macos/src/main.rs) | macOS executable shell. Embeds the account worker image and delegates to `axlauncher_host::run`. |
| `axlauncher_attributes` | [attributes](../../shared/attributes/src/lib.rs) | Zero-dependency compile-time `#[compat]` and `#[compat_scope]` proc-macro markers for tracked compatibility branches. |
| `axlauncher_i18n` | [i18n](../../shared/i18n/src/lib.rs) | Embedded desktop translation catalogs, locale-tag lookup with source-catalog and key fallback, and interpolation. It has no launcher, settings, UI or GPUI dependency, so the package can move to its own repository unchanged. The frontend maps `LauncherLanguage` to a locale tag and the UI crate applies it across windows. This is the one package whose tests live inside the crate (`src/tests.rs`) rather than under `tests/`, because a moved crate must still compile and test on its own; the move and its proof are recorded in the pull request that created it. |
| `axlauncher_policy_tests` | [tests](../../tests/tests) | Repository policies, architecture checks and cross-crate SPI contract tests. |

### Project description images

- Desktop callers use `core::desktop::content_catalog::images::project_image`. The
  gateway shares one runtime, admits up to eight concurrent HTTP requests, and
  starts a 15-second deadline at entry, including the gateway queue. Dropping
  the caller cancels outstanding work and releases its request slot.
- `network` owns the shared HTTP client, system DNS and proxy, URL and redirect
  validation, and the 8 MiB response cap. The gateway result preserves transport
  failure categories, HTTP status, and the server's minimum retry delay.
- `content-render` shares the loader across Markdown and HTML. Its eight load
  slots cover download and decode, so downloaded responses cannot build up. Time
  waiting for a load slot precedes the gateway deadline. The renderer allows
  two concurrent decodes globally and one per document. Each document owns its
  cache, up to 128 image requests, and a 128 MiB decoded pixel budget. A manual
  retry invalidates only transient failures whose minimum delay has elapsed.
  Injected transports must enforce the 8 MiB cap while receiving a response.
  The renderer checks the completed payload before decoding and charges SVG
  rasterization to the same pixel budget. SVG image references are skipped.

## Reusing and extending interfaces

1. Check the provider contracts in the inventory and the resource owner above.
   Reuse an existing port or function when it already has the required contract.
   Keep interfaces used inside a single system local, as launch does with `NativeReader`.
2. For new behavior shared across systems, define the port in the SPI crate
   for that role, implement it
   in its owning system and inject it into consumers. Shared domain values can
   be used directly. Keep one implementation of each parser, integrity check
   or atomic write operation in its owning crate.
3. Core systems normally depend only on domain and the SPI crates they use.
   Any crate that owns a compatibility branch may depend on `axlauncher_attributes` for compile-time marker macros; `axlauncher_attributes` itself has no dependencies.
   Launcher SPI uses domain and network SPI; download SPI uses network SPI.
   Modpack, State and Minecraft instances share the pack values and relative-path
   validation in `axlauncher_domain::pack`.
   Instance content uses launcher SPI, download SPI and the content index, with Core supplying the desktop adapters.
   App-facing code accesses the contracts through `core`, without an edge to
   another provider implementation.
   Only Core, the scheduler backend package and the scheduler frontend package
   link to `axlauncher_event` in production, and only Core composes or
   publishes the desktop bus. Frontend
   passes its Core event context to desktop services, reserves request
   completion slots and registers scoped subscriptions; it cannot name
   `EventBus` or publish. Workers can report only their versioned typed replies
   and cannot publish into the desktop bus.
   No production crate outside Core may hold an optional bus or a second
   callback path for event-covered state.
   State and launch may depend on storage for managed paths and atomic writes. Only
   storage may depend on its internal layout crate. The account
   worker uses storage, network, and the shared worker protocol.
   Java discovery uses storage for system locations and launch for executable
   probes and validation. Core calls it directly on a blocking thread.
   Core validates heap and display name edits in process with the
   `axlauncher_domain` rules before State commits them.
   Core reaches Modrinth through `axlauncher_content_catalog`, which owns the
   Network dependency.
   Installation reuses install progress and the loader selection contract.
   Install uses the SPI for planned files, storage for installation paths
   and atomic writes, network for metadata digest verification and launch for
   the shared version model and rules. The installation runtime reuses these
   plans, chooses a loader provider and uses the shared Java selection rules
   with the caller's registered paths and preferences. The loader calls `mc_version` for
   Maven build resolution. Installation starts vanilla acquisition and loader
   resolution together. Providers validate pinned versions before putting them
   in profile or installer URLs. A published profile or installer checksum can
   resolve a pin without a listing. Installation downloads Forge and NeoForge
   installer archives through the injected downloader before asking the provider
   for a profile. It builds installer destinations under `GameDir::libraries()`
   from the provider's Maven paths. Historical Forge coordinates may supply an
   alternate artifact, which installation tries after a confirmed HTTP 404. Keep calls across these edges within the listed purposes.
4. When ownership changes, update this guide and the
   [dependency policy test](../../tests/tests/crate_boundaries.rs) together.
   The test inspects production and build dependency declarations, including
   optional, renamed and target-specific dependencies. Review standard library
   I/O and calls through permitted dependencies against the resource table.
   The [SPI contract tests](../../tests/tests/spi_contract.rs) exercise consumers
   with replaceable providers.

`unsafe_code` is denied throughout the workspace. The only exceptions are the
verified image loader, the versioned account C ABI export,
contained processor trees and game process-tree containment in launch, and native game-window enumeration and close requests in game_window; a policy test checks each exact
file and function. Account workers remain live for in-flight work,
a pending profile selection, or sessions that have no recoverable credential
in the system store. Otherwise the last request closes the child and releases
its scratch files. Download batches queue files at a bounded width on Core's download thread. The engine admits connections and applies shared bandwidth limits.
Modrinth lookups share one in-process client and one provider cooldown.
Installation runs in process: Java registration returns the refreshed
selection before a loader retry, and the installation's own runtime lock
covers runtime writes. The host also observes every worker slot as `Spawn`, `Ready`, `Busy`,
`Idle`, `Drain`, `Reap` and `Crash`. Workers never publish desktop events; the
host maps those observations into `WorkerEvent` payloads in a worker scope.
Event payloads and diagnostics carry opaque identities, typed state and bounded
failure reasons only; no credential, token, provider URL or account secret
enters an envelope, receipt or trace.

## Desktop lifecycle and domain observations

`core::desktop::events::DesktopLifecycle` owns one bus and its runtime for
each desktop session. There is no optional or no-bus startup path and no fallback lifecycle:
`DesktopLifecycle::start` is a prerequisite, and an initialization failure is
propagated instead of opening a window without dispatch. Embedded worker mode
bypasses desktop bootstrap because it never composes a desktop bus.
Initialize worker file logging inside the loaded worker library's `serve`
boundary; do not install a second worker sink in the host bootstrap.

The system scope observes `Boot → Config → Secrets → Storage → Identity →
Accounts → ContentProviders → Ready`. Boot follows worker image configuration.
Config observes settings loading and Storage observes discovery through the
resolved paths. Recovered or read-only settings and incomplete discovery
report a partial stage. Secrets, device identity, accounts and content providers keep
their existing lazy initialization. Their startup events say `Deferred` when
available on demand. If data paths cannot be resolved, Storage reports a failure
and Identity and Accounts report unavailability. Ready records the main
window's construction outcome. Stages are recorded at most once. An early
shutdown drains whichever startup events were already admitted. Shutdown is not
a startup stage; it is admitted once through `close_with`.

Each observation runs the bus's pre-hooks, handlers and post-hooks. A veto or
cancellation changes dispatch and skips handlers for that event. The view
receives committed facts through a scoped post-hook even if an advisory
handler is vetoed or fails. Its bounded channel contains typed event envelopes.
Busy state, errors and focus remain in the view that owns the command.
Windows, Linux and macOS have no shared native quit interception point in
the current desktop shell. The bus streams failure diagnostics to Telemetry
while the app runs, independently of its recent trace. Shutdown is one ordered
sequence: stop worker intake and close event admission atomically with the
`Shutdown` event, drain admitted callbacks and outstanding reservations, flush
dispatch diagnostics, reap worker processes, flush and join the file sink, then release storage.
Workers release their storage handles and scratch directories during reaping,
and the shell drops its `DataDir` snapshots when it exits. A worker lifecycle
event is never published after intake closes. The diagnostic stream is bounded
and reports any overflow count at shutdown. Later shutdown requests do not
start a second reaper or emit a second lifecycle event.

Instance content refreshes use opaque session scopes keyed by directory.
They publish sampled progress in the instance lane and reserve one terminal
in the system lane. A request for a running instance coalesces with its
existing ticket. Desktop shutdown cancels content work before closing event
admission. A launcher-initiated folder move or deletion holds new refreshes
until the active refresh releases its file handles.

Account and instance writes reserve an event slot and identity before the
owner mutates durable data. The reservation counts toward the existing queue
limits. A closed or saturated bus returns a typed admission error before the
write. Failed, cancelled and unchanged writes release the slot. A successful
write publishes with the reserved identity, including during a normal
shutdown. An interrupted committed delivery is logged and counted in
`event.delivery_gaps` instead of stopping the launcher; storage stays the
truth, and the instance panel rereads a root whose state version moved past
the last delivered commit. Only a finalizer that panics during reservation,
commit or publication is fatal. Lifecycle telemetry and installation progress
are best-effort.

The account worker sends a typed `AccountCommit` before reading its next
snapshot. The desktop pipe reader consumes the reserved slot in commit order
even if the caller changes view or drops the request. A lost pipe during a
write without a commit receipt is a fatal consistency error. An ordinary
snapshot read failure still returns an error after the commit has been sent.
`AccountCommitted` carries the operation and any selection change. Switching
launchers carries the destination launcher's Minecraft selection. Creating a
launcher selects it, adding or signing in a Minecraft account can select it,
and removing the selected account deselects it. A removal can still report
pending credential deletion through its existing notice. Reads and repeated
selections publish no commit. The Accounts view applies the request result
after `AccountRequestSettled`. Its private snapshot and error remain in the
request result. `LaunchAccountSettled` requests a fresh snapshot for the
matching active service even when launch account resolution fails.

`AccountSessionApplied::RootChanged` observes the desktop data-root selection
in the system scope after settings load and the current account snapshot is
accepted. The OS determines the device root user. `InstanceSessionApplied`
observes selection after the view applies it in the profile root's scope.
These selections are session state. Failed, cancelled and unchanged
selections emit no session observation. Names, paths, device-user digests,
provider URLs and credentials stay out of the domain event payloads.

Desktop instance commits carry a portable profile UUID, an opaque data root and
a monotonic revision in the profile root's scope. Core holds a per-profile-root
lock across the owning State write and event admission, so concurrent writes
publish in commit order. Manifest edits also retain the original identity and
field checks, including rollback on a failed folder move. The events distinguish
new profiles, name and folder changes, heap overrides, machine-local Java
preferences and removal. Removal records whether State recycled the folder or
permanently deleted it. Invalid, cancelled and unchanged edits publish no
instance commit.

The instance list subscribes to commits in its current profile root. Profile
writes reserve both the commit and its possible session-selection event
atomically. The view rereads authoritative discovery and discards old
revisions. It uses opaque, session-local folder identifiers to retain a
moved selection when portable UUIDs are duplicated. It also retains an
explicit selection made after a queued creation. The same subscription
handles profiles published after modpack installation. Profile settings,
Java preferences and session selection have typed paths to invalidate launch
diagnostics.
The Java panel applies its catalog request result after `JavaRequestSettled`.

Each desktop install attempt has an opaque installation scope and carries the
instance UUID when the request comes from a saved profile. Core observes
preparation, start, progress and one `InstallTerminal` outcome after worker
cleanup and any required loader profile write. Worker replies for progress,
cancellation and Java provisioning retries are typed. An explicit retry
creates a new attempt.
Progress observations are sampled at most once per 250 ms per attempt and
identical consecutive samples are skipped. The existing progress channel gets
every original worker update. The install reserves its terminal event in the
shared system scope before starting and the view subscribes to that event
identity, so an attempt does not hold a scope lane of its own. The states name
request and retry, preparation, download transfer, loader and processor work,
verification and finalization. The profile refresh and Java panel consume the
terminal outcome through that event path; no install completion callback
reaches the view. Account and Java request
completions follow the same shared-scope, event-identity rule. The bounded
queue records telemetry overload rejections. Admitted events keep their IDs
across handler attempts. An attempt that ends without reporting an outcome
publishes one failed terminal instead of losing the result.

Finalize modpack changes under the owning root’s commit order. Keep provider
URLs and suspended staging out of events. Follow the
[event model](../../docs/architecture/event-model.md) for command finalization.

Reserve the launch scope and terminal identity before subscribing. Publish
exactly one terminal outcome for every attempt, including failures before spawn
and dropped attempts. For a spawned process, publish after observing exit.
Launch payloads carry only the attempt identity, state and a bounded failure
reason, never a session or account credential. The post-launch account refresh
continues through `LaunchAccountSettled`; the view projects launch state from
the same typed event stream.

## Panel subscriptions

Each panel owns one `frontend::event_subscriptions::PanelSubscriptions` value.
Subscriptions are created while the panel is constructed or after its data
root scope changes, never from `render`. Rebinding to a different scope or
resetting the owner drops the previous generation before the next one starts;
dropping the panel drops every subscription and its foreground projection.
Registration labels make repeated binding idempotent. A panel subscribes only
to the exact scope it displays, so one window or data root cannot receive
another scope's account, instance, install or launch events. A stale envelope
that was already queued is checked against the current scope before it changes
panel state. Each subscription also drains its inbox during app quit, before the
desktop bus starts draining, so a panel retained until process teardown cannot
hold a reservation open.
An active install or launch watcher is operation-scoped rather than a panel
scope binding: the root view keeps it until its terminal, so switching data
roots cannot strand the row in `Running`. The watcher drops with its panel.

No panel may trigger a second refresh or completion callback for account,
instance, install, launch or worker state that the bound event path already
covers. Committed state reaches the view through its exact-scope subscription;
a request-private result reaches its caller only after the reserved settling
event. Reaching past that path for event-covered state is a boundary violation.

The Downloads panel subscribes to `EventScope::Downloads` and rereads the
revisioned task snapshot. It samples transfer counters while visible and active.

Repeating progress and snapshot notifications use a latest-value mailbox.
The dispatch post-hook replaces the newest sample instead of growing a queue,
so a slow panel redraws once with the newest state and never delays dispatch.
Ordered committed state keeps its bounded channel and treats overflow as a
consistency failure. Request terminals keep a separate one-slot reliable
channel, and the view consumes the latest progress sample before applying the
terminal outcome, so coalescing cannot hide completion. Loading, empty, error
and retry state stay in the panel that owns the request.
System-scope account session notifications stay ordered: replacing one root's
notification with another would lose the refresh for the panel that is
currently displayed.

## Remaining request-local surfaces

These surfaces stay request-local because they are not boundary events for
durable account, instance, install, launch or worker state:

- The sign-in stage callback in `DesktopAccounts::sign_in` carries a transient
  browser URL or device code to the panel that owns the request. It is a UI
  prompt, not committed account state; `AccountCommitted` records the worker
  commit, and `AccountRequestSettled` plus `AccountSessionApplied` carry the
  view's durable facts.
- Initial settings, path, account and profile discovery loads at startup or an
  explicit reload are boundary reads. They establish the snapshot before the
  scoped subscription generation, so they are not refresh triggers for
  event-covered state.
- Pure validation, formatting, parsing and path helpers do not publish events.
  A command result that changes no durable state remains its caller's value.

Worker lifecycle observations stay host-only and use the same exact-scope
subscription mechanism when a worker surface needs them.

## Proposing a boundary change

If a better design would cross a documented boundary, explain the trade-off to
the user before changing the implementation, the dependency graph or its checks.

1. Name the exact rule, resource owner and callers involved. Describe the best
   design that fits the current contract, including which existing port or
   helper it would reuse and the concrete problem that would remain.
2. Describe the proposed ownership or interface change. Compare the two designs
   on the behavior the user needs, coupling, testing and maintenance. Give
   evidence for the expected benefit and identify the cost and risks.
3. Ask the user to approve the specific boundary change. Wait for explicit
   agreement before implementing it. If the user chooses the existing boundary,
   proceed with the design that fits it.
4. After approval, deliver the implementation, the revised ownership and caller
   rules in this guide, and the corresponding contract or policy tests in the
   same change. Update the root guide if a repository-wide rule also changes.
