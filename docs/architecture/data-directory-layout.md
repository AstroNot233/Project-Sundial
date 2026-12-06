# Data directory layout

The desktop host resolves one immutable `DataDir` before starting file
logging, the desktop event lifecycle or GPUI. Storage owns path construction.
Each operation holds the snapshot it started with. Registered native Minecraft
directories keep their own game layout.

## Layers

| Level | Physical root | Phase 2 layout |
| --- | --- | --- |
| L0 global | `AXLauncher` under the platform user data directory, or the explicit development root | `.axolotl/device-users`, `.axolotl/share`, `.axolotl/data/content.db`, `.axolotl/cache` and `.axolotl/tmp` |
| L1 device user | `<L0>/<device-user-id>` | `.axolotl/logs`, `.axolotl/archives.json`, `.axolotl/rollout.json`, `.axolotl/javas.json` and `.axolotl/launchers.json` |
| L2 archive | `<L1>/<archive-id>` when installed, or the launch working directory when portable | `.axolotl/archive.json`, `.axolotl/settings.json`, `.axolotl/profiles` and, for portable archives, `.axolotl/share` |
| L3 Minecraft account | `<L2>/<mc-account-id>` when selected | `identity.json`, `cosmetics/` and `preferences.json` under `.axolotl`. Optional in the snapshot. |

`DataPath::Root` identifies the active application data directory (installed L0
or portable L2). `DataPath::Workspace` resolves to L2 `.axolotl`, and
`DataPath::Profiles` resolves its `profiles` child. `DataDir::layers()` is the
only accessor for L1 and L2 roots. Settings, accounts and Java documents use the
layer that owns them rather than `DataPath::Root`.

The game tree is `share`. It contains versions, libraries, assets, classifier
archives at `natives/archive`, extracted natives at `natives/extracted`, managed
Java runtimes and the pinned authentication agent. The L0 cache also holds
worker images, content icons and download diagnostics. Worker scratch has a
separate parent within the cache so a bad task scratch directory cannot stop
worker image extraction.

## Startup cascade

| Order | Evidence | Result |
| --- | --- | --- |
| Portable scan | Working directory contains a real `.axolotl` directory whose only entries are the real `profiles` and `share` directories, this build's managed documents and lock files, or managed quarantine/staging residue | Use this directory as portable L2 with platform L0 and L1 |
| P1 | Executable has valid installer metadata | Use the platform installed roots |
| P2 | Executable matches an OS registration or a conventional system installation path | Use the platform installed roots |
| P3 | `AXLAUNCHER_DATA_DIR` is nonempty | Use it as the isolated installed L0 |
| Initialization | No preceding match, working directory is beside the executable, bundle or AppImage, and `.axolotl` is absent | Publish the portable root structure atomically in the working directory |
| Installed fallback | No preceding match and working directory is elsewhere | Use the platform installed roots |
| Occupied or unreadable | The portable target is occupied or cannot be scanned, and no installed evidence or override applies | Report a path error and preserve the existing directory |

Phase 2 resolves the state documents during the same early startup:

1. Resolve L0, L1 and L2 with the cascade above.
2. Read or create L2 `.axolotl/archive.json`, then register or reconcile it in
   L1 `.axolotl/archives.json`.
3. Resolve the selected Minecraft account ID to `Option<L3>`.
4. Install file logging and start the desktop lifecycle.
5. Load L2 `.axolotl/settings.json` through the settings pipeline.

The archive registry and settings document are available before the window and
the event lifecycle exist. A missing L3 directory is not an error.

Platform install registrations include Windows App Paths and matching Axolotl
uninstall records. System paths include AXLauncher under Windows Program Files,
`/usr/bin/axlauncher`, `/usr/local/bin/axlauncher`, `~/.local/bin/axlauncher`,
the default Nix user profile or NixOS system profile, and `AXLauncher.app`
in the system or user Applications directory. A Linux loader wrapper can
supply its launcher path through the existing `AXLAUNCHER_EXECUTABLE`
environment variable. To initialize a portable archive, launch from the
writable directory containing the executable, bundle or AppImage. A valid
existing archive still wins from any working directory.

## L1 documents

`archives.json`, `rollout.json` and `launchers.json` use schema 1.
`javas.json` uses schema 2. Every writer holds the sibling `.lock` file.

```json
{
  "schema_version": 1,
  "archives": [
    {
      "archive_id": "aaaaaaaaaaaaaaaaaaaaaaaaaa",
      "root_path": "/path/to/archive",
      "executable_path": "/path/to/axlauncher",
      "mode": "installed"
    }
  ]
}
```

The installed default archive reserves the nil UUID, encoded as 26 `a`
characters. A portable archive without an `archive.json` receives a random
archive ID. Archive reconciliation has four outcomes:

| Outcome | Condition | Effect |
| --- | --- | --- |
| Registered | No registry entry has the archive ID | Append the current root and executable |
| Unchanged | The registered root and executable match | Leave the registry untouched |
| Moved | The registered root differs, and its `archive.json` is absent or carries another ID | Update `root_path` and `executable_path` in place |
| Copied | The registered root still exists with the same archive ID and is a different physical directory | Write a new archive ID into the current `archive.json`, then append the new entry |

`javas.json` schema 2 stores preferred runtimes by major, registered executable
paths, machine-local profile preferences and Minecraft-folder preferences. It
is the only Java catalog; the former L0 root `javas.json` is not read.

`launchers.json` schema 1 stores device-user launcher-account names, the
selected launcher and retired keyring references:

```json
{
  "schema_version": 1,
  "launchers": [{ "id": "00000000-0000-0000-0000-000000000000", "name": null }],
  "selected_launcher": "00000000-0000-0000-0000-000000000000",
  "retired_credentials": []
}
```

Minecraft identities are not stored here. It replaces the former monolithic
`accounts.json`.

`rollout.json` schema 1 reserves the experiment bucket, cloud-control flags and
blue/green release channel:

```json
{
  "schema_version": 1,
  "experiment": { "bucket": "a", "variant": null },
  "cloud_control": { "enabled": false, "flags": {} },
  "release": { "active": "blue", "blue_version": null, "green_version": null }
}
```

No business path consumes rollout state in phase 2; the document and its lock
are available to later phases.

## L2 documents

`archive.json` schema 1 is the archive identity and its selected Minecraft
account:

```json
{
  "schema_version": 1,
  "archive_id": "aaaaaaaaaaaaaaaaaaaaaaaaaa",
  "name": "Default",
  "selected_account": "bbbbbbbbbbbbbbbbbbbbbbbbbb"
}
```

`selected_account` is the L3 directory ID, not a credential or profile name.
`settings.json` schema 1 keeps the existing launcher preferences and their
quarantine/read-only policy. A document that does not parse is moved to the
same L2 directory as `.axolotl/settings.json.invalid`, with `.1`, `.2` and so
on when earlier quarantine files exist; defaults are then written and the
stored bytes are never overwritten. Both documents use a sibling `.lock` file.
`SettingsClient`, the scheduler pipeline and the settings finalizer remain the
only settings read/write path; the document location changed, not the
pipeline.

## L3 documents

An L3 directory is named by the 26-character Minecraft account directory ID. It
is a UUID-v5 value whose input includes the account kind, so an offline account
and a Microsoft account with the same profile UUID keep separate identities. A
Yggdrasil account also includes the profile and server UUIDs, so the same
profile on two servers cannot share an identity directory.

`identity.json` schema 1 stores the launcher-account ID and the Minecraft
identity with its OS Keyring `CredentialRef`. It never stores a refresh token,
access token or password. `preferences.json` schema 1 stores account-level game
presets and playtime. `cosmetics/` is created with the identity.

An archive with no L3 children is a valid empty state: account snapshots are
empty, the selected account is absent, and startup and settings still succeed.
When an identity exists but the machine's keyring lacks its credential, the
account is reported as `SignInRequired`; a keyring read failure reports
`StoreUnavailable`. Neither condition aborts startup or rewrites the identity.

## IDs and worker transport

Directory identifiers are 16 bytes encoded using RFC 4648 Base32 in lowercase
without padding. The 26-character representation uses `a-z2-7` and requires
zero trailing pad bits. Device-user IDs encode the first 16 bytes of
`SHA-256("axlauncher:device-user:v2\0" || OS || "\0" || machine_id || "\0" || os_principal)`.
The per-principal binding under L0 preserves an established local namespace
when native identity probes fail or become available. The `os-principal` and
`local-installation` hashes use their own `axlauncher:<kind>:v2\0` domains.

Archive IDs encode UUID bytes directly. The installed default archive reserves
the nil UUID. Minecraft account directory IDs are the namespaced UUID-v5 values
described above. Worker `DataRoots` version 2 carries L0, L1, L2, optional L3
and `RunMode`. It preserves native path encoding and rebuilds paths without
probing platform settings. The Accounts and Install worker exports are version
2. Workers inherit the existing credential environment sanitization. Keyring
entries are scoped by device-user principal, archive ID and credential UUID, so
a copied archive does not share credentials with its source.

## Install marker

The `.axolotl-install.json` contract belongs to `axlauncher_install_marker`,
which the installer depends on as well. `InstallMarker` reads the marker beside
the executable on Windows and Linux, or under `Contents/Resources` in the macOS
application bundle. Schema 1 requires `channel` and `installer_kind` tokens and
a positive Unix timestamp in seconds in `installed_at`. Invalid metadata does
not satisfy P1. Read errors produce a startup diagnostic and allow the
remaining checks to run. `axlauncher_storage::write_install_marker` publishes
the marker atomically, because atomic publication stays in storage. The Nix
installed binary ships the marker next to the real executable, including when
invoked through a profile symlink. Reproducible Nix builds use their source
epoch as the packaging timestamp. Portable artifacts omit the marker. Installer
authors using arbitrary prefixes should publish it so a launch from the
installation directory is also recognized as installed.

## Breaking changes

Phase 2 does not migrate the former root documents. An existing
`<root>/accounts.json`, `<root>/settings.json` or `<root>/javas.json` is left
untouched and is not read. Users sign in again to create L3 identities, the
launcher creates L2 settings defaults, and Java discovery rebuilds the L1
catalog. Account selection is now one archive-level `selected_account`, not a
separate selection per launcher. Saved accounts scoped to a legacy hex
device-user ID still require re-adding under the current namespace. Account
removal moves L3 directories to hidden `.removed-*` staging before documents
are rewritten and deletes them afterwards, so an interrupted removal never
leaves a discoverable identity. A device-user record missing for an existing L3
identity is recovered under the anonymous launcher; credentials missing on the
current machine still report `SignInRequired`.

## Later phases

Phase 3 introduces resource links, reuse and broken-link repair. Phase 4 adds
archive switching and cross-process restart.
