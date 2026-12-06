<!-- SPDX-FileCopyrightText: 2026 Axolotl Team -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Event-subscription model v2

This specification is normative for the launcher's command, dispatch,
finalization and frontend-subscription architecture. It supersedes designs in
which the frontend held backend service handles, services published their own
terminal events, or the UI thread waited for backend work.

`Scheduler`, `Pipeline` and `Handler` are working roles. The scheduler ships as
the independent library family `axlauncher_scheduler`; the Rust types
implementing these roles may use different names. `AppFacade` names the
collective typed command/query surface currently composed of services such as
`SettingsClient`; it is not a requirement for a new wrapper type.
`DesktopEvents` is the existing event-bus boundary. The library family lives at
`shared/scheduler` and is not a backend owner. Phase 3D starts directly in the
final location; there is no interim `core::desktop::scheduler` implementation.

The family has two packages. `axlauncher_scheduler` owns the frontend-facing
surface (`SchedulerError`, `Reply`, `UiKey`, `FrontendScheduler`) and common
contract re-exports. `axlauncher_scheduler_backend` owns `BackendScheduler`,
`Limits`, lane admission, `Pipeline`, `Command`, `Handler` and `Finalizer`.
This is compile-time isolation: the frontend depends only on the common package
and cannot name backend types. Cargo feature unification would make a
feature-gated single crate unsafe for this rule. Core depends on the backend
package; the boundary tests forbid `axlauncher_frontend ->
axlauncher_scheduler_backend`.

## Requirement

The frontend and backend share one asynchronous scheduler library but run
isolated role instances. Each backend module declares one event handler. A
backend-role pipeline identifies and dispatches messages in explicit priority
order, honours handler stops, and finalizes the chain by committing once and
publishing one terminal event. Host owns process lifecycle only. The UI thread
never blocks on backend work.

## Topology

```text
OS
└─ Host (process boot shell: lifecycle, mode dispatch, wiring, drain)
   ├─ shared libraries: axlauncher_scheduler (UI) and axlauncher_scheduler_backend
   │  (queue, priority, backpressure, timers, pipeline)
   ├─ Frontend
   │  ├─ FrontendScheduler: UI admission, command submission, render callbacks
   │  └─ core::desktop AppFacade -> typed Command/Query
   └─ Backend
      ├─ BackendScheduler
      │  └─ Pipeline
      │     └─ Handlers (one module-level handle per backend module)
      └─ DesktopEvents -> EventBus
```

The data path is:

```text
Frontend
  -> FrontendScheduler for UI admission
  -> core::desktop AppFacade
  -> Command/Query envelope
  -> BackendScheduler
  -> Pipeline
  -> Handler chain in priority order
  -> Pipeline finalizer
  -> DesktopEvents -> EventBus
  -> subscribed frontend view
```

The host is outside both the frontend and backend layers. It does not implement
business behaviour.

## Roles

### Host

The host is the process boot shell. It initializes observability, dispatches
worker mode before creating a GUI, starts the desktop event lifecycle, backend
scheduler instance and pipeline, injects the core facade and subscription
handles into the frontend, and drains the backend instance on exit. The
frontend constructs its own role instance. Host may decide process mode and
startup order; it must not implement domain rules or mutate launcher state.
The host resolves and starts Core through `core::host_bootstrap` and embeds
images from the worker owner. Frontend code uses `core::desktop`, not the
host bootstrap port or lower-level crates.

### Scheduler

`axlauncher_scheduler` and `axlauncher_scheduler_backend` form one pure
scheduling library family with two isolated runtime instances. It has no global
or static mutable state. The package boundary and the concrete handle make the
isolation explicit: `FrontendScheduler` is the frontend role and
`BackendScheduler` is the backend role. Each instance owns its queues, priority
domains, cancellation scopes and execution context.

The frontend instance schedules only UI-side admission, command submission and
rendering callbacks. It never receives, constructs or calls the backend instance,
backend handlers or the pipeline. The backend instance schedules only command
handling, the handler chain and pipeline finalization. The backend never
schedules UI tasks. Cross-boundary traffic is limited to typed Command/Query
envelopes and subscribed events.

The backend scheduler instance is the only asynchronous dispatch entry behind
the core `AppFacade` surface. The frontend still calls `core::desktop`; that
facade delegates to the backend instance and keeps the frontend contract
unchanged. It:

- accepts typed `Command` and `Query` envelopes from `AppFacade`, with
  read-only DTOs;
- assigns or propagates a correlation id for every envelope;
- owns queue admission, priority ordering, backpressure, cancellation, timers
  and asynchronous task spawning;
- schedules asynchronous work with concurrency limits and timeouts;
- returns asynchronous replies through a future, one-shot channel or an
  equivalent callback;
- owns admission of long-running work.

The scheduler does not decide domain outcomes, read or write persisted state,
or publish state and terminal events. It must not expose backend owners,
workers, transaction objects, event-bus registrations or transport types to the
frontend.

`AppFacade` remains the public backend command/query surface. The backend
scheduler instance is its entry and asynchronous dispatcher, not a second
parallel API. The common `axlauncher_scheduler` package depends only on
`axlauncher_event` and contract handler/envelope traits. The backend package
additionally depends on the common package. Neither depends on
`axlauncher_core`, a business owner, the frontend application or a worker. Core
installs the concrete module handlers and the finalization callbacks that commit
through owner APIs and publish through `DesktopEvents`.

### Pipeline

The pipeline is the event conduit between the scheduler and the module
handlers. It:

- identifies the event type and scope;
- deduplicates event ids in a bounded idempotency window;
- dispatches to handlers in descending explicit priority;
- honours `Stop` and ends the remaining chain;
- returns the completed chain to the finalizer;
- finalizes exactly once after the chain finishes.

Finalization means one linearized transition for a correlation:

1. reserve terminal delivery capacity through `DesktopEvents` before any
   durable side effect;
2. commit the resulting state once through the owning module APIs;
3. publish exactly one terminal event through `DesktopEvents`;
4. bridge dispatch diagnostics and metrics to observability.

Steps 2 and 3 run through the finalization callbacks installed by core. The
scheduler package owns the sequence and failure semantics; core owns the
concrete owner commit and the only production event-bus boundary.

Only the pipeline may publish state, progress and terminal events for a
command. `DesktopEvents` remains the only production owner and publisher of the
event bus; the scheduler may link `axlauncher_event` for envelope and handler
types, but it never creates, owns or publishes through a production bus. The
pipeline calls the core-owned boundary rather than bypassing it. Diagnostic
lifecycle events remain on the same controlled boundary.

### Handlers

Every backend module declares exactly one module-level handle. A handle may
route several sub-kinds internally, but it is the module's single event entry
point. A handle:

- has an explicit priority for each event kind it serves;
- receives the event envelope and committed state/version, not another
  module's transaction internals;
- performs only asynchronous, module-owned work;
- returns `Continue` or `Stop` (`StopPropagation` in the event-callback API);
- never calls another module's internals;
- never publishes committed, progress or terminal events directly.

A handler may prepare module-owned data and return an operation result to the
pipeline. Durable commit remains the pipeline finalizer's responsibility.
Files or records produced while preparing a result are disposable staging
artifacts: they are not visible committed state, and the pipeline either
promotes them during finalization or discards them on failure.
Worker-facing modules implement this through their host adapter; workers
themselves never receive event-bus handles and never publish events.

### Frontend

The frontend owns UI state, input handling, view rendering and panel-scoped
subscriptions. It:

- may depend on the pure `axlauncher_scheduler` library and construct only its
  own frontend-role instance;
- sends Command/Query envelopes only through the `core::desktop` facade, which
  delegates to the backend-role instance;
- never receives, constructs or calls the backend instance, backend handlers or
  pipeline;
- holds no backend owner, worker, transaction or event-bus handles;
- renders only DTOs and committed event payloads;
- uses reliable delivery for terminals and latest-value delivery for progress;
- never blocks its main thread on I/O, locks, joins, channels or synchronous
  backend calls.

## Message and state semantics

| Kind | Direction | Contract |
| --- | --- | --- |
| `Command` | Frontend -> core facade -> backend scheduler instance | Requests a mutation. Carries a correlation id and returns an asynchronous reply. |
| `Query` | Frontend -> core facade -> backend scheduler instance | Reads a committed snapshot. It is read-only, may not mutate state or publish events. |
| `Event` | Pipeline -> handlers/subscribers | Typed envelope with event id, correlation id, scope, schema version, top-level committed state version and payload. |
| `State` | Pipeline finalizer -> subscribers | A committed snapshot for one correlation and scope. Never published by a handler. |
| `Terminal` | Pipeline finalizer -> subscribers | Exactly one final success, failure or cancellation outcome. Never dropped and never published by a handler. |

`EventEnvelope` carries event id, schema version, scope, correlation id,
causation id, trace context and the optional committed `state_version` in its
metadata. Phase 3D PR2 changes the envelope schema and bumps each desktop
`EventPayload::SCHEMA_VERSION` to 2 through Core's shared schema constant.
The settings and profile scopes assign a positive state version after a
successful change inside their serialized commit and publication sequences.
Versions are session-local and comparable
within an exact scope. Commands, failed or unchanged terminals, and progress
that carries no committed state leave the field empty. Causation preserves
tracing and correlation identity. It leaves the new version to the publisher,
even within the same scope.

Settings and instance consumers order committed state by `state_version`.
Both payloads use the same envelope representation for ordering. Content
refreshes and reads retain their separate content read-model revision.

Desktop consumers receive `EventView` through scoped `DesktopEvents`
subscriptions. The view exposes the scope and state version without a
registration or publication API. Core owns the reliable inbox overflow policy
and subscription diagnostics.

Delivery rules:

- delivery is at least once;
- event ids make redelivery idempotent within a bounded dedupe window;
- a dedupe-window eviction permits redelivery, so handlers and commits must
  remain idempotent;
- per-scope order is preserved where the scope is serialized;
- terminal events are reliable and never dropped;
- progress events are latest-value and may be coalesced;
- a scan or refresh that has moved to a newer state version may ignore an older
  progress sample;
- consumers never infer state from a handler's private transaction internals.

## Ring and finalization rules

Dispatch order is descending priority. Equal priorities retain registration
order in the current bus implementation. A handler returns `Continue` to pass
the event to the next handler or `Stop` to end the remaining chain. The
`StopPropagation` outcome is the event-bus representation of `Stop`.

After the chain returns to the pipeline, the finalizer:

- commits at most once;
- publishes exactly one terminal event;
- publishes a failure terminal and commits nothing when the chain fails;
- never commits partial handler state;
- treats publication failure after a successful commit as fatal divergence,
  not as a condition for continuing with a different path.

This is the ring invariant: work moves through the chain, but only the pipeline
closes the ring. A handler failure, timeout, cancellation or panic is contained
by the scheduler; the pipeline discards the uncommitted result and emits a
failure terminal when the operation has been admitted.

## Async-first rules

- The UI main thread only receives input, emits commands/queries and renders
  asynchronous callbacks.
- All business work runs in asynchronous tasks. The scheduler owns concurrency
  limits, backpressure, timeouts and cancellation.
- Handlers never run on the UI thread.
- Queries also return through the asynchronous scheduler surface; a synchronous
  disk or network read on the UI thread is a boundary violation.
- Long-running commands are cancellable end to end.
- Progress is delivered as a latest-value projection; terminal results use a
  reliable channel.
- If a task is cancelled before finalization, no durable state is committed.
  Cancellation after the finalizer starts is resolved by the finalizer's
  single terminal outcome.

## Failure and rollback

- Terminal capacity is reserved before the durable mutation. If capacity
  cannot be reserved, the command is rejected before it changes state.
- The pipeline finalizer is the only commit point. A handler error, invalid
  input, timeout or panic leaves no partial commit.
- A committed state and its terminal event form one linearized transition. If
  delivery cannot complete after commit, the process fails fast rather than
  continuing with subscribers missing committed state.
- A failed operation publishes one failure terminal. It does not publish a
  success state later on the same correlation.
- Retried delivery reuses the event id and must be idempotent.
- A handler must not compensate for failure by writing a second fallback path.
  There is one dispatch path and one finalization path.

## Mapping onto the current repository

| Model role | Current or initial placement | Migration rule |
| --- | --- | --- |
| Host | `host/entry` after Phase 2 | Keep boot, worker dispatch, lifecycle and drain only; add scheduler/pipeline start and stop. |
| Scheduler library | `axlauncher_scheduler` at `shared/scheduler` and `axlauncher_scheduler_backend` at `shared/scheduler-backend` | Shared pure packages; the frontend-facing package exposes no backend API. Common and backend packages depend on `axlauncher_event` as described above. No global or static mutable state. |
| Scheduler instances | Frontend role in `frontend/app`; backend role wired by `axlauncher_core` | Separate queues, priority domains, cancellation scopes and execution contexts. Frontend cannot access backend handlers or pipeline; backend cannot schedule UI. |
| Pipeline | Backend scheduler instance in `axlauncher_scheduler_backend` | Add type/scope identification, handler priority and stop, then delegate commit/publication to core-supplied finalization callbacks. The frontend instance never runs it. |
| Handlers | One per backend module | Migrate settings, modpacks, instances/java/catalog, accounts/install/launch, then remaining owners. |
| AppFacade | `core::desktop` public typed surface | Keep read-only DTOs; make every mutation enter the backend-role scheduler instance. |
| DesktopEvents | `core::desktop::events` | Keep sole event-bus ownership and publication, reservation before commit, controlled subscriptions, diagnostics and shutdown drain. |
| EventBus | `axlauncher_event` | Keep zero workspace dependencies and its priority, stop, dedupe and reservation primitives. |
| Frontend | `frontend/app` | Replace direct service handles and calls with core facade commands/queries and scoped subscriptions. It may depend on `axlauncher_scheduler` only for its isolated frontend-role instance; never obtain backend handlers, pipeline or instance. |

The existing event substrate in `backend/event` already provides typed envelopes,
priority callbacks, `StopPropagation`, bounded deduplication, reservations and
draining. The scheduler, pipeline finalizer and module-handler migration are
the remaining architecture work; this document does not claim they are already
implemented.

Migration is strictly incremental by owner. Facades and direct calls are
replaced at the source, never kept as a second path or fallback:

1. Phase 3A settings facade;
2. Phase 3B modpack facade;
3. Phase 3D scheduler, settings, modpacks and global heap;
4. Phase 3C instances, Java and catalog facades, which enter directly as
   handlers;
5. accounts, install, launch and remaining owners.

Phase 3D injects the Core-owned modpack facade at bootstrap. Inspection is an
asynchronous query. Each install or resume runs as a cancellable command with
its own reliable terminal, correlated with the versioned profile event if an
instance is committed.

Phase 3C routes data-root selection and reload through the backend queue.
The frontend keeps the previous root until the newest accepted reply arrives
and discards replies for closed views. Root loading retains the settings
owner's initialization and quarantine policy; discovery itself publishes no
events. Instance commits carry a tree snapshot, so subscribers apply the
versioned result without rediscovering the tree on the UI thread.

## Preserved invariants

- Public Modrinth lookups run in an embedded Worker. Authenticated CurseForge
  lookups run in the desktop process. `core::secrets` resolves
  `CURSEFORGE_API_KEY` and Core supplies it to the authenticated catalog
  transport. The native Worker launcher strips the key from child environments.
  Keep launcher application secrets out of workers, frontend code, event
  payloads, logs and installation plans. The
  [secret boundary tests](../../tests/tests/curseforge_secret_boundary.rs)
  enforce where the key may be loaded and used.
- `axlauncher_event` has zero workspace dependencies.
- Only the host bootstraps the desktop process, and only the controlled event
  boundary owns and publishes through the production event bus.
- No `mod.rs` files are introduced.

## Non-goals

- This model does not introduce a second bus, a compatibility facade or a
  fallback direct-call path.
- It does not move worker implementations into the main process or allow
  workers to publish events.
- It does not allow `axlauncher_scheduler` to depend on `axlauncher_core`,
  business owners or `DesktopEvents`; those are wired by core through contracts.
- It does not share scheduler queues, cancellation scopes, execution contexts or
  mutable scheduling state between frontend and backend roles.
