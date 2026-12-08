<!-- SPDX-FileCopyrightText: 2026 Axolotl Team -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Download tasks and the transfer control plane

Use this guide when code downloads files, shows download progress, or changes
download limits. `download_engine` executes every launcher file transfer in the
download worker. Core's `desktop::downloads::DownloadCenter` is the in-memory
read model of user-visible tasks. The Downloads page reads its snapshots and sends typed user requests. Engine protocol behavior is in
[crate ownership](crates.md#download-protocol-behavior).

## Rules

1. Get a launcher file downloader only from a task stage:
   `StageHandle::downloader` or `pack_downloader`. Core does not export the
   worker `Downloads` or its route. The desktop-private untracked constructor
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
9. Counters never shrink except for the current attempt's bytes. Declared totals come from `set_expected`. In-flight bytes are capped at the expected size,
   settled by the final successful sample and removed if the file fails. Labels and reasons
   in snapshots are display text. Keep URLs out of events and logs.
10. Change the host and worker sides of a wire frame in one commit.
    `drain_transfer` must accept every per-request frame the worker can send.
    Throttle per-request progress separately from the global stats sample.
11. The host holds the storage lock that covers every relayed write until the
    transfers it guards settle. That is the game tree lock for game files, and
    the runtime lock, taken through `HoldRuntime`, for Java runtime files.
    Choose the guard from the validated destination, not from a tag the worker
    supplies. The install worker never takes the runtime lock itself.
12. A relayed install transfer belongs to the install stage that is running
    when the frame arrives. This relies on install phases never overlapping in
    the worker. Add an explicit purpose tag before making them overlap.
13. Engine limits come from one host-global value stamped on every `Transfer`,
    because the download worker restarts with a fresh engine. `Configure` via
    `notify_if_running` only speeds up an update and may be skipped.
14. A downloader newtype forwards `batch()` and `hold()`. The default `batch`
    would drop the worker lease.
15. `DownloadCenter` closes before event dispatch closes. It then refuses new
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
