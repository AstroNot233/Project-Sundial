<!-- SPDX-FileCopyrightText: 2026 Axolotl Team -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Event-subscription model v2

This specification is normative for the launcher's command, dispatch,
finalization and frontend-subscription architecture. It supersedes designs in
which the frontend held backend service handles, services published their own
terminal events, or the UI thread waited for backend work.

`Scheduler`, `Pipeline` and `Handler` are working architectural names. They do
not require crates or public Rust types with those names. `AppFacade` names the
collective typed command/query surface currently composed of services such as
`DesktopSettings`; it is not a requirement for a new wrapper type.
`DesktopEvents` is the existing event-bus boundary. The first implementation
placement for the scheduler is `core::desktop::scheduler`; Phase 6 records the
final package placement.

## Requirement

The frontend and backend are separated by one asynchronous scheduler. Each
backend module declares one event handler. A pipeline identifies and dispatches
messages in explicit priority order, honours handler stops, and finalizes the
chain by committing once and publishing one terminal event. Host owns process
lifecycle only. The UI thread never blocks on backend work.

## Topology

```text
OS
└─ Host (process boot shell: lifecycle, mode dispatch, wiring, drain)
   ├─ Scheduler (the only frontend/backend boundary: command entry and async scheduling)
   │  └─ Pipeline (event identification, priority dispatch, stop, finalization)
   │     └─ Handlers (one module-level handle per backend module)
   └─ Frontend (sends Command/Query only; subscribes to committed events only)
```

The data path is:

```text
Frontend
  -> Command/Query envelope
  -> Scheduler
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
worker mode before creating a GUI, starts the desktop event lifecycle,
scheduler and pipeline, injects the scheduler surface and subscription handles
into the frontend, and drains them on exit. It may decide process mode and
startup order; it must not implement domain rules or mutate launcher state.

### Scheduler

The scheduler is the only backend boundary the frontend may call. It:

- accepts typed `Command` and `Query` envelopes from `AppFacade`, with
  read-only DTOs;
- assigns or propagates a correlation id for every envelope;
- schedules asynchronous work with concurrency limits, backpressure,
  cancellation and timeouts;
- returns asynchronous replies through a future, one-shot channel or an
  equivalent callback;
- owns admission of long-running work.

The scheduler does not decide domain outcomes, read or write persisted state,
or publish state and terminal events. It must not expose backend owners,
workers, transaction objects, event-bus registrations or transport types to the
frontend.

`AppFacade` remains the public command/query surface. The scheduler is its
entry and asynchronous dispatcher, not a second parallel API.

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

Only the pipeline may publish state, progress and terminal events for a
command. `DesktopEvents` remains the only production event-bus linker and
publisher; the pipeline calls it rather than bypassing it. Diagnostic lifecycle
events remain on the same controlled boundary.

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

- sends `Command` and `Query` envelopes only through the scheduler surface;
- holds no backend owner, worker, transaction or event-bus handles;
- renders only DTOs and committed event payloads;
- uses reliable delivery for terminals and latest-value delivery for progress;
- never blocks its main thread on I/O, locks, joins, channels or synchronous
  backend calls.

## Message and state semantics

| Kind | Direction | Contract |
| --- | --- | --- |
| `Command` | Frontend -> scheduler | Requests a mutation. Carries a correlation id and returns an asynchronous reply. |
| `Query` | Frontend -> scheduler | Reads a committed snapshot. It is read-only, may not mutate state or publish events. |
| `Event` | Pipeline -> handlers/subscribers | Typed envelope with event id, correlation id, scope, schema version, committed state version and payload. |
| `State` | Pipeline finalizer -> subscribers | A committed snapshot for one correlation and scope. Never published by a handler. |
| `Terminal` | Pipeline finalizer -> subscribers | Exactly one final success, failure or cancellation outcome. Never dropped and never published by a handler. |

The current `EventEnvelope` already carries event id, schema version, scope,
correlation id, causation id and trace context. A committed-state version is
carried by payloads such as `SettingsCommitted`; adding it directly to the
envelope is a Phase 3D implementation decision, not a reason to create a
second event model.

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
| Scheduler | `core::desktop::scheduler` (working placement) | Wrap `AppFacade` operations and own task admission. Phase 6 records the final directory/package placement. |
| Pipeline | Scheduler-owned module around the existing event bus | Add type/scope identification, handler priority and stop, then move commit/publication into one finalizer. |
| Handlers | One per backend module | Migrate settings, modpacks, instances/java/catalog, accounts/install/launch, then remaining owners. |
| AppFacade | `core::desktop` public typed surface | Keep read-only DTOs; make every mutation enter through the scheduler. |
| DesktopEvents | `core::desktop::events` | Keep sole event-bus linkage, reservation before commit, controlled subscriptions, diagnostics and shutdown drain. |
| EventBus | `axlauncher_event` | Keep zero workspace dependencies and its priority, stop, dedupe and reservation primitives. |
| Frontend | `frontend/app` | Replace direct service handles and calls with scheduler commands/queries and scoped subscriptions. |

The existing event substrate in `apps/event` already provides typed envelopes,
priority callbacks, `StopPropagation`, bounded deduplication, reservations and
draining. The scheduler, pipeline finalizer and module-handler migration are
the remaining architecture work; this document does not claim they are already
implemented.

Migration is strictly incremental by owner. Facades and direct calls are
replaced at the source, never kept as a second path or fallback:

1. Phase 3A settings facade;
2. Phase 3B modpack facade;
3. Phase 3C instances, Java and catalog facades;
4. accounts, install, launch and remaining owners.

Phase 3B's modpack facade must expose asynchronous command completion and must
not remain constructible by the frontend once the scheduler entry exists. That
adjustment is planned for Phase 3D; the Phase 3B branch is not modified here.

## Preserved invariants

- `CURSEFORGE_API_KEY` and every other secret stay inside `core::secrets`; they
  never enter workers, frontend code, event payloads, logs or installation
  plans.
- `axlauncher_event` has zero workspace dependencies.
- Only the host bootstraps the desktop process, and only the controlled event
  boundary links the production event bus.
- No `mod.rs` files are introduced.

## Non-goals

- This model does not introduce a second bus, a compatibility facade or a
  fallback direct-call path.
- It does not move worker implementations into the main process or allow
  workers to publish events.
- It does not prescribe a crate split for the scheduler before its ownership
  boundary is proven.
