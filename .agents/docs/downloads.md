<!-- SPDX-FileCopyrightText: 2026 Axolotl Team -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Download tasks and the transfer control plane

Use this guide when code downloads files, shows download progress, or changes
download limits. `download_engine` executes every launcher file transfer in the
download worker. Core's `desktop::downloads::DownloadCenter` is the in-memory
read model of user-visible tasks. The Downloads page only reads it and sends
cancel requests. Engine protocol behavior is in
[crate ownership](crates.md#download-protocol-behavior).

## Implementation status

The rules below are the target contract. A rule marked Planned is not yet
enforced, and existing code may still violate it. Do not rely on a Planned
rule, and do not add new code that violates any rule.

| Rules | Delivered with | State |
| --- | --- | --- |
| 1 (task-scoped downloaders), 5, 8, 9, 14, 15 | Downloads page and diagnostic tasks | Planned |
| 3, 4, 6, 7, 12 | Installation tasks | Planned |
| 1 (content and catalog flows) | Content and catalog tasks | Planned |
| 1 (no exported worker downloader) | Modpack task | Planned |
| 10 | Live transfer bytes | Planned |
| 2 (Java runtime objects), 11 | Java runtimes through the engine | Planned |
| 13 | Download limits | Planned |

Each implementing change marks its rules In effect and corrects any detail
that the implementation settled differently. Remove this table once every
rule is in effect.

## Rules

1. Get a launcher file downloader only from a task stage:
   `StageHandle::downloader` or `pack_downloader`. Core does not export the
   worker `Downloads` or its route. The crate-private untracked constructor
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
9. Counters never shrink except for the current attempt's bytes. Expected
   totals come from `expect`. In-flight bytes are capped at the expected size,
   replaced on completion and removed when the file fails. Labels and reasons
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
3. Download only through `stage.downloader(..)`. Call `expect` when the total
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
| PackFiles, ManualFiles, Overrides | modpack service | the install plan |
| ContentFiles | content, catalog and diagnostic flows | the request |
| Publish | the owner's final commit | none |

A modpack task in the manual-files stage needs action. The Downloads page can
abandon it, which cancels the task, or skip the missing manual files, which
resumes the install without them. Both requests go to the modpack view that
owns the pending install.
