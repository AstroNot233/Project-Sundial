# In-process events

`axlauncher_event` owns typed lifecycle dispatch. `EventPayload` declares a
category, phase and nonzero schema version for each Rust payload type.
`EventEnvelope::new` assigns a UUID and a wall-clock timestamp.
`EventEnvelope::caused_by` takes a new scope and copies the cause's correlation
ID into the new envelope. Scope keys use variants and opaque UUIDs. Rust type
identity selects callbacks. The type name in diagnostics is a compile-time
label for this process. `Observed` classifies a payload whose typed state
describes one of several stages or outcomes.

## Registration and dispatch

Declare linked callbacks with `event_handler!(Payload, options, filter, function)`,
`hook!(pre, Payload, options, filter, function)` or
`hook!(post, Payload, options, filter, function)`. The compiler checks the
function signature and that its future is `Send`. `EventBus::new` loads the
linked registrations on the current time-enabled Tokio runtime.
`EventBus::register` installs a typed `Registration` in one exact scope. Keep
the returned `ScopedRegistration` alive for the desired lifetime. Each dispatch
takes a snapshot when the event reaches the head of its scope queue.

The bus rejects duplicate callback IDs when the payload type, stage and scope
filters overlap. IDs may repeat across disjoint scopes, payload types or
stages. For inventory entries, registration order is lexical module and source
file order, then line, column and ID. Runtime registrations follow inventory
entries in the order the registry accepts them.

Each event runs pre-hooks, then handlers, then post-hooks. Within each stage,
higher priority runs first and registration order breaks ties. A pre-hook
that returns `Veto` or `Cancel` skips the remaining pre-hooks and all handlers.
`StopPropagation` skips the remaining handlers and preserves effects already
applied. Callback errors, timeouts and unwinding panics produce typed failures
and dispatch continues. Post-hooks observe the same decision, stop label and
handler counts. A post-hook runs once even when dispatch is vetoed or cancelled.

## Admission, delivery and shutdown

`try_publish` admits events in FIFO order within an exact scope. Active scopes
run independently. A bus with `S` active scopes and `Q` waiting slots per
scope retains at most `S × (Q + 1)` admitted events. The default is 32 active
scopes and 64 waiting events per scope. A full scope or active-scope limit
rejects the new event immediately with its original envelope, so the publisher
can retry admission with the same ID. Idle lanes return their capacity.

With the process and runtime alive, an admitted event reaches a decision. If
the pre-hooks allow dispatch, every matching handler receives at least one
attempt unless an earlier handler stops propagation. Retryable handler errors
and timeouts retry immediately, within the same scope and up to the configured
attempt budget (three by default). Permanent errors and panics end that
handler's attempts. A retry
retains its event ID and can repeat effects already applied by the same handler.
Use the event ID as the idempotency key for those effects. Hooks have one
attempt each. Deadlines rely on callbacks yielding to Tokio.

An event ID is reserved until dispatch finishes, then deduplicated against the
most recent completed events across the bus (4,096 by default). Vetoed,
cancelled and failed dispatches also enter this window. Once an ID is evicted,
it can be accepted again. The queue, window and trace live for this bus
instance. Process termination discards them.

`Delivery::wait` reports the dispatch outcome. Dropping the receipt leaves
delivery running. `close` stops new admission. `close_with` reserves one
additional slot for a final event and stops admission atomically, even when
the regular limits are reached. It preserves FIFO within the final event's
scope. `shutdown` waits for all active scopes to drain. Runtime termination
interrupts pending receipts.
Callbacks may enqueue follow-up events. Await their receipts and bus shutdown
outside callbacks to avoid waiting on the current dispatch.

## Diagnostic data

`trace` returns the bounded ring of recent outcomes in insertion order. It
records rejections, failed attempts, interrupted events and completed
dispatches. A failed attempt with `will_retry == false` or a rejected event
with a capacity error is a terminal failure in the ring. Old entries are
evicted at capacity (1,024 by default).

`EventBus::with_diagnostics` also returns a bounded stream of callback failures,
capacity rejections and interrupted events. Successes do not occupy its slots.
Consume the stream during the session. `shutdown` closes it after draining the
bus, and `missed` counts records omitted when the stream was full.

Use credential-free payloads, opaque scope IDs and source-level callback
labels. The envelope's `Debug` output and the trace contain only metadata and
typed outcomes. The bus emits no logs and discards callback error and panic
details. The process panic hook runs before an unwind is caught, so callback
panic messages must also be credential-free.

The desktop integration and its account and installation observation points
are described in the [crate ownership guide](../../.agents/docs/crates.md#desktop-lifecycle-and-domain-observations).
