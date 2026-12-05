# Data directory layout

The desktop host resolves one immutable `DataDir` before starting file
logging, the desktop event lifecycle or GPUI. Storage owns path construction.
Each operation holds the snapshot it started with. Registered native Minecraft
directories keep their own game layout.

## Layers

| Level | Physical root | Phase 1 layout |
| --- | --- | --- |
| L0 global | `AXLauncher` under the platform user data directory, or the explicit development root | `.axolotl/device-users`, `.axolotl/share`, `.axolotl/data/content.db`, `.axolotl/cache` and `.axolotl/tmp` |
| L1 device user | `<L0>/<device-user-id>` | `.axolotl/logs` |
| L2 archive | `<L1>/<archive-id>` when installed, or the launch working directory when portable | `.axolotl/profiles` and, for portable archives, `.axolotl/share` |
| L3 Minecraft account | `<L2>/<mc-account-id>` when selected | Optional in the snapshot. Phase 1 startup leaves it absent. |

`DataPath::Root` identifies the active application data directory (installed L0
or portable L2). `DataPath::Workspace` resolves to L2 `.axolotl`.
`DataPath::Profiles` resolves its `profiles` child. Existing transactional
settings, accounts and Java documents continue to use `DataPath::Root` and
their current schemas in this phase. Device-user scoping of accounts uses the
ID captured in the snapshot.

The game tree is `share`. It contains versions, libraries, assets, classifier
archives at `natives/archive`, extracted natives at `natives/extracted`, managed
Java runtimes and the pinned authentication agent. The L0 cache also holds
worker images, content icons and download diagnostics. Worker scratch has a
separate parent within the cache so a bad task scratch directory cannot stop
worker image extraction.

## Startup cascade

| Order | Evidence | Result |
| --- | --- | --- |
| Portable scan | Working directory contains a real `.axolotl` directory whose entries are the real `profiles` and `share` directories | Use this directory as portable L2 with platform L0 and L1 |
| P1 | Executable has valid installer metadata | Use the platform installed roots |
| P2 | Executable matches an OS registration or a conventional system installation path | Use the platform installed roots |
| P3 | `AXLAUNCHER_DATA_DIR` is nonempty | Use it as the isolated installed L0 |
| Initialization | No preceding match, working directory is beside the executable, bundle or AppImage, and `.axolotl` is absent | Publish the portable root structure atomically in the working directory |
| Installed fallback | No preceding match and working directory is elsewhere | Use the platform installed roots |
| Occupied or unreadable | The portable target is occupied or cannot be scanned, and no installed evidence or override applies | Report a path error and preserve the existing directory |

Phase 1 uses the portable directory shape as its startup contract. Platform
install registrations include Windows App Paths and matching Axolotl uninstall
records. System paths include AXLauncher under Windows Program Files,
`/usr/bin/axlauncher`, `/usr/local/bin/axlauncher`, `~/.local/bin/axlauncher`,
the default Nix user profile or NixOS system profile, and `AXLauncher.app`
in the system or user Applications directory. A Linux loader wrapper can
supply its launcher path through the existing `AXLAUNCHER_EXECUTABLE`
environment variable. To initialize a portable archive, launch from the
writable directory containing the executable, bundle or AppImage. A valid
existing archive still wins from any working directory.

## IDs and worker transport

Directory identifiers are 16 bytes encoded using RFC 4648 Base32 in lowercase
without padding. The 26-character representation uses `a-z2-7` and requires
zero trailing pad bits. Device-user IDs encode the first 16 bytes of
`SHA-256("axlauncher:device-user:v2\0" || OS || "\0" || machine_id || "\0" || os_principal)`.
The per-principal binding under L0 preserves an established local namespace
when native identity probes fail or become available. The `os-principal` and
`local-installation` hashes use their own `axlauncher:<kind>:v2\0` domains.

Archive and Minecraft account IDs encode the UUID bytes directly. The
installed default archive reserves the nil UUID. The account API can encode a
Minecraft profile UUID for use as an L3 directory component.

Worker `DataRoots` version 2 carries L0, L1, L2, optional L3 and `RunMode`.
It preserves native path encoding and rebuilds paths without probing platform
settings. The Accounts and Install worker exports are version 2. Workers
inherit the existing credential environment sanitization.

## Install marker

`InstallMarker` reads and atomically writes `.axolotl-install.json` beside the
executable on Windows and Linux, or under `Contents/Resources` in the macOS
application bundle. Schema 1 requires `channel` and `installer_kind` tokens and
a positive Unix timestamp in seconds in `installed_at`. Invalid metadata
does not satisfy P1. Read errors produce a startup diagnostic and allow the
remaining checks to run. The Nix installed binary ships the marker next to
the real executable, including when invoked through a profile symlink.
Reproducible Nix builds use their source epoch as the packaging timestamp.
Portable artifacts omit the marker. Installer authors using arbitrary
prefixes should publish it so a launch from the installation directory
is also recognized as installed.

## Later phases

Phase 2 introduces archive registration and reconciliation, rollout and Java
documents at L1, archive and settings documents at L2, and account identity,
cosmetics and preferences at L3. Phase 3 introduces resource links, reuse
and broken-link repair. Phase 4 adds archive switching and cross-process
restart. Phase 1 leaves old files and credentials in place. Saved accounts
scoped to a legacy hex device-user ID require re-adding and signing in again
under the new namespace.
