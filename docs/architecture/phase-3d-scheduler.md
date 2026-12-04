<!-- SPDX-FileCopyrightText: 2026 Axolotl Team -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Phase 3D: scheduler adoption

This plan implements the event-subscription model v2. The normative contract is
[`event-model.md`](event-model.md); this document records the Phase 3D
sequencing, package split and known gaps. It is deliberately implementation
detail for one phase, not a second event model.

Status: Phase 3D is in progress after Phase 3A and Phase 3B. The owner chose to
run Phase 3D before Phase 3C, so instances, Java and the catalog will join the
scheduler directly as handlers without a second migration.

## Package split

The scheduler is one library family with two packages:

| Package | Location | Contents |
| --- | --- | --- |
| `axlauncher_scheduler` | `shared/scheduler` | `SchedulerError`, `Reply`, `UiKey`, `FrontendScheduler` and the common contract re-exports used by both roles |
| `axlauncher_scheduler_backend` | `shared/scheduler-backend` | `BackendScheduler`, `Limits`, lane admission, `Pipeline`, `Command`, `Handler` and `Finalizer` |

The split is a compile-time boundary, not a runtime role check. Cargo feature
unification would make a single crate's backend feature visible to every
dependent in the same build, so the frontend package depends only on
`axlauncher_scheduler` and cannot name a backend type. Core depends on
`axlauncher_scheduler_backend`, which re-exports the common contract types.
No API in the common package can reach a backend queue, handler, finalizer or
pipeline.

Both packages are pure libraries: they have no global or static mutable state,
no owner, no `axlauncher_core`, no `DesktopEvents` and no worker. Runtime
libraries such as `futures`, `tokio`, `thiserror` and `tracing` are allowed.
`axlauncher_scheduler` may link `axlauncher_event` for envelopes and common
types; only core owns and publishes the production bus.

The frontend constructs only a `FrontendScheduler`. The backend instance is
owned by `DesktopEvents`; only core exposes the typed facade and the
finalization callbacks. Commands cross the boundary as typed envelopes and
replies; the frontend never receives a backend instance, handler or pipeline.

## PR sequence

1. **PR1, scheduler and settings.** Add both scheduler packages, the backend
   pipeline and its isolation tests, then migrate settings end to end.
   Settings becomes the first handler, its writes return asynchronous replies,
   and the four frontend settings submission sites use `FrontendScheduler`.
2. **PR2, envelope state version.** Add the committed `state_version` as a
   top-level `EventEnvelope` field, bump affected schema versions, update every
   publisher and subscriber, and delete `InstanceCommitted.revision` and
   `SettingsCommitted.revision` in favour of the envelope field. The content
   read-model revision stays. There is no dual encoding or fallback decoder.
3. **PR3, modpacks.** Move installation and resume onto asynchronous backend
   commands with cancellation, pipeline-published latest-value progress and one
   reliable terminal. The frontend no longer constructs `DesktopModpacks` or
   holds an install handle.
4. **PR4, global heap.** Move the global heap edit through the pipeline so
   `settings.json` has one writer sequence, deleting
   `instance_settings::set_global_heap`.

PR1 is one pull request with three ordered commits: scheduler crate and
pipeline; settings core; frontend, policy and documentation. Each later PR is
self-contained and deletes the synchronous path it replaces.

## PR1: settings end to end

### Admission and pipeline

`BackendScheduler` owns per-scope FIFO lanes, active-scope admission, bounded
queues, timeouts, a cancellation scope and shutdown drain. `Pipeline` owns the
stable descending-priority handler order, contains handler deadlines and
panics, honours `Continue`/`Stop`, then finalizes once:

1. reserve terminal capacity through the core finalizer without waiting;
2. run handlers against the event envelope and committed state;
3. commit once through the owning module;
4. publish the optional state event and exactly one terminal event;
5. wait for the terminal delivery before resolving the reply.

A handler error, deadline, panic or cancelled chain discards prepared data,
publishes one failure terminal and commits nothing. A publication failure after
a successful commit is fatal divergence. The pipeline has no second commit or
publish path.

### Settings

`SettingsCommand` carries one of the existing settings mutations. The settings
handler validates and normalizes input, produces a change list and a view, and
returns it to the pipeline. `SettingsFinalizer` reserves a state slot and a
terminal slot together with `try_reserve_pair`, runs `state::update_settings`
inside `spawn_blocking`, publishes `SettingsCommitted` only when something
changed, and always publishes exactly one `SettingsRequestSettled` with
`Committed`, `Unchanged` or `Failed`.

`DesktopSettings` remains the core-owned wiring; the frontend receives the
`SettingsClient` command surface rather than constructing the owner facade.
Every write returns a `Reply<SettingsSnapshot, SettingsCommandError>`. The old
synchronous write path and its per-root settings mutex are deleted. `load_at`
remains a synchronous main-thread read in PR1 and is recorded as a Phase 3C
gap.

### Frontend

`FrontendScheduler` runs on GPUI's foreground executor. It accepts a UI key,
a reply future and a render callback. A later submission with the same key
supersedes the earlier render; cancelling pending work is generation-based.
Settings terminals use the reliable submission path, so every admitted result
is applied in order; a data-root change cancels pending callbacks. The four
existing settings submission sites submit through it, so the window does not
wait for the document lock or disk I/O.

## PR2: committed-state ordering

The backend scheduler's FIFO lane already serializes writes and publication
for each settings root. The profile writer's existing per-root commit guard
does the same for instances. These scopes have distinct identities even when
they resolve to the same path. Core advances each scope's version only for a
successful state change. Instance selection reads that same version as a
watermark so a delayed creation cannot replace a newer explicit selection.

PR1 settings already use the private reply as the UI projection path. PR2
returns a clone of the published `SettingsCommitted` envelope in that reply,
after reliable terminal delivery. The window projects only increasing versions
for the scope bound by its client, so a late reply cannot replace a newer
snapshot. Changing the data root cancels callbacks from the previous client
and clears the watermark.
The committed terminal carries the same version, and unchanged requests
return an empty successful reply and an unversioned terminal. Failed requests
retain their error reply and unversioned terminal.

All desktop event schemas advance for the header change. Existing progress
observations carry no committed settings or profile version. The content
index still uses its own revision to reject late refresh samples.

## PR3: modpack attempts

Desktop bootstrap injects `ModpackClient`. Archive inspection uses the
backend scheduler's read-only query path and parses the selected archive off
the event executor. The install and resume commands share one handler and
finalizer. Each attempt uses a fresh installation scope for progress, a
cancellation signal and a reliable System-scope terminal reservation made
before admission. The Java panel uses that terminal to refresh provisioned
runtimes without starting a second install event chain.

The handler plans with Core's CurseForge catalog capability and prepares a
private staged instance. It routes shared game preparation through the
existing worker adapter. Pack and game progress combine into latest-value
samples and flow through the pipeline. The finalizer arbitrates cancellation
before entering promotion. It reserves instance change capacity and publishes
the workspace profile or native Minecraft version under the existing per-root
commit guard with the next state version. Progress and terminals are
correlated to the attempt and carry no profile-root version. Replies settle
after reliable terminal delivery. The
scheduler limits one attempt to 24 hours; ordinary acquisition errors remain
resumable.

A manual file or retriable preparation failure can suspend an attempt. Core
holds the staged data and returns an opaque resume token and private prompts.
Resuming consumes the token and uses a fresh attempt, reusing the staged
files and any completed game preparation. Releasing the token releases the
private staging. The frontend holds the cancellation capability, scoped
progress subscription and read-only results.

## PR4: global heap edits

The settings handler validates the requested heap through the embedded settings
worker. The request contains only the heap choice; the expected current value
stays in Core. The settings handler deadline includes cold worker startup and
the validation reply. The finalizer compares the expected heap against the
latest document under the same writer lock used by ordinary settings commands.
Both commands share the per-root scheduler lane and committed version sequence.
Cancelling before finalization leaves the document unchanged. After
finalization starts, the reliable terminal determines the outcome.

The heap editor applies committed snapshots through the ordinary settings reply
projection. The editor's scope guards its feedback, while the settings scope
and version guard the snapshot. Per-instance overrides retain their own edit
path and are not rewritten.

## Known gaps

- The main-thread `load_at` reads in `panel/mod.rs` and
  `panel/environment/mod.rs` are still synchronous. They need an asynchronous
  load-data-root query with stale-root handling in Phase 3C.
- Shutdown can still wait while another process holds `settings.lock`.
  `state::update_settings` uses an unbounded cross-process lock. PR1 moves that
  wait from the UI thread to the backend drain; adding a lock deadline is a
  separate change.

## Verification

PR1 covers priority ordering, `Stop` truncation, duplicate event-id rejection,
failure without commit, exactly one terminal, reply-after-delivery, per-scope
FIFO, admission limits, shutdown drain, state-before-terminal ordering for
settings, unchanged settings publishing only a terminal, and UI-thread
non-blocking behaviour. The full repository gates are run from the repository
root as required by `AGENTS.md`.
