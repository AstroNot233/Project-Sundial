<!-- SPDX-FileCopyrightText: 2026 Axolotl Team -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Download tasks and the transfer control plane

Use this guide when code downloads files, shows download progress, or changes
download limits. `download_engine` executes every launcher file transfer on
Core's single download thread. Core's `desktop::downloads::DownloadCenter` is the in-memory
read model of user-visible tasks. The Downloads page reads its snapshots and sends typed user requests. Engine protocol behavior is in
[crate ownership](crates.md#download-protocol-behavior).

## Rules

1. Get a launcher file downloader only from a task stage:
   `StageHandle::downloader` or `pack_downloader`. Core does not export its
   transport `Downloads` or its route. The desktop-private untracked constructor
   serves only authlib-injector preparation, and a policy test pins its caller.
2. Metadata requests use `Network` and appear as a stage. Never register them
   as files. Every file byte reaches the shared engine, including Java runtime
   objects.
3. One user action is one task. Only its owner (`TaskOwner`) sets the outcome.
   Nested work, such as the game installation inside a modpack import, receives
   `TaskStages` and finishes only its own stages.
4. An owned install task takes its outcome from the same `InstallOutcome` that
   publishes `InstallTerminal`, after the profile or instance write. A caller
   refused with `DownloadsClosed` still publishes its reserved terminal.
5. Downloaders, closures and the page never hold a `TaskOwner`. They hold
   `TaskStages`, a `StageHandle` or a `TaskId`, and cancel by ID. Dropping an
   owner without an outcome records Failed, or Cancelled while it needs action.
6. Stages only move forward within an attempt. A Java retry does not reopen a
   Done stage, totals keep their maximum, and Pending stages end as Skipped.
   A new attempt calls `reset_install_stages`. Add every repeating `Progress`
   variant to the install sampling rule.
7. Only the owner's final publish calls `begin_commit` on the task
   cancellation. After that the task can no longer be cancelled.
8. `DownloadTasksChanged` carries only a revision and is published in
   `EventScope::Downloads`, never in `EventScope::System`, whose slots install
   and content terminals reserve. The page rereads `snapshot()`, samples byte
   counters while a task runs, and never starts follow-up work from a
   notification.
9. Counters never shrink except for the current attempt's bytes. Declared totals come from `set_expected`. Each transfer's
   in-flight bytes live in an atomic counter the engine advances; snapshots sum
   them, capped at the expected size, settle them on success and drop them if
   the file fails. Labels and reasons in snapshots are display text. Keep URLs
   out of events and logs.
10. Engine futures are not `Send`, so every transfer runs on Core's download
    thread. Callers hand it an owned request and await the reply; a transfer
    stops when its cancellation fires or its caller stops waiting.
11. An installation holds its game and workspace locks for the whole
    in-process run, and its own runtime lock for Java runtime files, so every
    transfer it starts settles under those locks.
12. A transfer started by an installation belongs to the install stage that is
    active when it starts. Install phases never overlap; add an explicit
    purpose tag before making them overlap.
13. `configure_limits` applies the settings' connection and bandwidth limits to
    the shared engine immediately.
14. `DownloadCenter` closes before event dispatch closes. It then refuses new
    tasks and cancels running ones.

## Adding a task type

1. Add a `DownloadTaskKind` variant and any new `StageKind`. The frontend
   matches both exhaustively, so labels and icons fail to compile until added.
2. Begin the task where the user action is accepted, before spawning work, so
   the page can cancel it at once.
3. Download only through `stage.downloader(..)`. Call `set_expected` when the total
   is known, and select on `stages.cancellation().cancelled()`.
4. Map the flow's result to `TaskOwner::finish` in one place.
5. Test the stage sequence, cancellation before and after commit, and owner
   drop.

## Stage sources

| Stage | Started by | File totals from |
| --- | --- | --- |
| GameMetadata | `Progress::Version` | none |
| LoaderInstaller | `Progress::Loader` | relayed transfers |
| GameFiles | `Progress::CheckingFiles` | `Progress::Downloading { total }` |
| JavaRuntime | `Progress::Java` | `Progress::RuntimeFiles { total }` |
| LoaderProcessors | `Progress::Processors` | none |
| PackArchive | modpack service | the selected catalog file |
| PackFiles, ManualFiles, Overrides | modpack service | the install plan |
| ContentFiles | content, catalog and diagnostic flows | the request |
| Publish | the owner's final commit | none |

A modpack task can wait for optional choices or for manual files. The
Downloads page routes actions by task ID to the session's modpack attempt
registry. Skipping resumes without the missing files. Abandoning releases
the staging lease and cancels the task.
