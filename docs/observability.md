<!-- SPDX-FileCopyrightText: 2026 Axolotl Team -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Observability coverage

`axlauncher_observability` owns the shared vocabulary. The event bus keeps its
typed, in-process delivery contract; it records spans and timing but never
depends on the observability crate. Core bridges bus observations into metrics
and hooks. Network and worker crates may record the same metrics and spans
without taking ownership of another resource.

## Logs

`axlauncher_host::run` installs one `tracing-subscriber` with an `EnvFilter`
before desktop lifecycle startup. Local defaults are `info,axlauncher=debug`; CI
defaults are `warn,axlauncher=info`. `AXLAUNCHER_LOG` overrides the filter and
`AXLAUNCHER_LOG_FORMAT=json` selects JSON for both console and file output.
In worker mode the host executable installs no subscriber; the loaded
library's `serve` entry initializes its own subscriber and file sink from
`AXLAUNCHER_LOG_ROOT` and `AXLAUNCHER_LOG_KIND` before sending `Ready`.

Structured fields use stable names: `event_id`, `event_kind`, `event_phase`,
`event_scope`, `trace_id`, `span_id`, `parent_span_id`, `operation`,
`outcome`, `duration_ms`, `worker_kind`, `worker_id`, `worker_state`,
`state_version`, `instance_change` and `error_kind`.

`Secret`, `Redacted` and `UrlSummary` are the only approved wrappers for values
that could carry credentials. `UrlSummary` retains scheme, host and port only;
user info, path, query and fragment are omitted. Tests capture a formatted log
line and prove that a secret and a signed URL never reach the output.

## Tracing

`TraceContext` carries an opaque `trace_id`, `span_id` and optional
`parent_span_id`. Event envelopes create a root context and copy it to every
caused event. `EventBus` creates `event.dispatch` and `event.callback` spans.
Install, launch, storage, network, download and worker request paths use
`axlauncher_observability::operation_span` or `OperationGuard`.

Worker requests carry the same fields in `axlauncher_observability::TraceContext`. The worker server
echoes them on every `Event` and `Finished` frame, so host-side logs can join a
worker reply to the event that started it. Worker payloads and error strings
never enter a trace field.

## File Logging

`axlauncher_observability::file_sink` is a built-in thin file sink. It does not
use `tracing-appender` or a third-party rolling-file crate. A dedicated
`std::thread` consumes a bounded `sync_channel` with `try_send`; the tracing
callback never blocks on disk I/O.

Files live under `DataDir::path(DataPath::Logs)`:

```text
<data_dir>/logs/<module>/main-YYYY-MM-DD.log
<data_dir>/logs/<module>/worker-<kind>-YYYY-MM-DD.log
```

Each module directory is created lazily on its first record. Files are flat:
no `YYYY/MM` nesting, no rename-based rotation, no archive directory and no
compression. A date change closes that module's previous handle and opens the
new local date directly, so a restart appends to the existing day file.

`ModuleRouting::ByTarget` maps desktop events with `route_module`. The
allowlist and routing table are:

| Module | Targets |
| --- | --- |
| `app` | `axlauncher_core`, `axlauncher_domain`, `axlauncher_spi`, `axlauncher_observability`, `axlauncher_host`, platform crates, `axlauncher_mmc_convert`, and the fallback for third-party or unknown targets |
| `ui` | `axlauncher_ui`, `axlauncher_frontend`, `axlauncher_content_render` |
| `event` | `axlauncher_event`, `axlauncher_scheduler`, `axlauncher_scheduler_backend` |
| `storage` | `axlauncher_storage`, `axlauncher_storage_layout`, `axlauncher_state` |
| `accounts` | `axlauncher_accounts` |
| `downloads` | `axlauncher_download_engine`, `axlauncher_download_spi` |
| `install` | `axlauncher_install`, `axlauncher_install_runtime`, `axlauncher_loader`, `axlauncher_mc_version`, `axlauncher_modpack` |
| `launch` | `axlauncher_launch` |
| `java` | `axlauncher_java_discovery` |
| `settings` | `axlauncher_instance_settings` |
| `content` | `axlauncher_content_catalog`, `axlauncher_content_index`, `axlauncher_instance_content`, `axlauncher_mod_metadata`, `axlauncher_modrinth` |
| `network` | `axlauncher_network`, `axlauncher_network_spi` |
| `worker` | `axlauncher_worker` |

`ModuleRouting::Fixed` sends every record of a worker process to one validated
module as `worker-<kind>-YYYY-MM-DD.log`, so a worker never shares a file with
the desktop process.

The daily date comes from the record timestamp in the system-local zone.
`jiff::TimeZone::try_system()` supplies the zone; if it is unavailable, the
sink warns once on stderr and uses UTC. Tests inject a clock whose zone makes
the UTC boundary deterministic.

### Retention and safety

The cleaner accepts a logs root as a path and has no storage-layout
dependency. `RetentionPolicy::default()` keeps **7 days**: `max_age` is
`Some(7 days)` and there is no file-count, byte or compression policy. Sweeps
run on the cleaner thread at startup, every 30 minutes, and after a date
rollover. Rotation requests coalesce into one pending sweep. Shutdown wakes
the cleaner and takes priority over that request after any in-progress sweep.

Every sweep enforces these invariants:

- It scans only the 13 allowlisted one-level module directories and never
  recurses into nested directories.
- The writer and cleaner use capability handles for module and daily-file
  operations. They reject symlinks, junctions and Windows reparse points at
  the root, module and daily-file entries. The writer appends only to
  regular files with one hard link.
- It deletes only `main-YYYY-MM-DD.log` or
  `worker-<kind>-YYYY-MM-DD.log` names with a real calendar date and a
  worker kind of 1 to 48 ASCII lowercase letters, digits, underscores
  or hyphens. The writer and cleaner share these naming rules.
- It protects open files by filesystem identity, including after a rename.
  Immediately before unlinking, it rechecks the file's identity, size and
  modification time under the lock shared with the writer. An external
  process can still change a directory entry between the final check and
  the name-based unlink.
- It skips future modification times and files modified within the last
  10 minutes. It reads at most 1000 entries per module directory per sweep
  and keeps the directory iterator for the next sweep when it reaches
  that limit.
- A locked or denied deletion is skipped and counted; no sweep error is
  reported through `tracing`, so logging cannot recurse.

### Configuration and lifecycle

`FileSinkConfig` carries the logs root, routing mode, process identity,
format, file level, queue capacity and retention policy. `AXLAUNCHER_LOG`
still sets the global `EnvFilter` ceiling; the file level can only narrow it.

File logging is enabled by default in the desktop and worker processes.
`AXLAUNCHER_LOG_FILE=off` disables it; `false`, `0`, `no` and `disabled` are
equivalent, while `on`, `true`, `1`, `yes` and `enabled` explicitly enable it.
`AXLAUNCHER_LOG_FILE_LEVEL` accepts `off`, `error`, `warn`, `info` (default),
`debug` or `trace`. Invalid values are reported on stderr and leave the
documented default in place. File logging has no UI setting in v1.

The host resolves one snapshot using the [data directory startup cascade](architecture/data-directory-layout.md#startup-cascade).
The selected device-user layer determines `DataPath::Logs` before startup
stages are observed. The sink uses `StderrAndFile`; a file failure
degrades to stderr without preventing the window from opening. If the data
root itself cannot be resolved, the host keeps stderr logging and reports
the path error through the normal startup notice.

The host passes the resolved `DataPath::Logs` root as `AXLAUNCHER_LOG_ROOT`, the
worker kind as `AXLAUNCHER_LOG_KIND`, and its functional directory as
`AXLAUNCHER_LOG_MODULE` while spawning it, after credential sanitization. The
worker library's `serve` entry initializes a `Fixed` sink in
the library's own tracing registry before sending `Ready`, so records from
network, storage, request dispatch and other linked library code reach the
worker file. The host executable does not install a second sink for the same
process. Worker output is file-only when file logging is enabled; stderr is
reserved for bounded diagnostics that the host forwards into its own log.
When worker file logging is disabled, its handoff variables are missing, or
the file sink cannot start, the worker installs a WARN-and-above, plain-text,
ANSI-free stderr subscriber. Ordinary worker info and debug records therefore
never become host warnings. A worker logging setup failure remains non-fatal.
Worker modules and filename kinds are:

| Worker library | Module directory | File prefix |
| --- | --- | --- |
| downloads | `downloads` | `worker-downloads` |
| accounts | `accounts` | `worker-accounts` |
| java-discovery | `java` | `worker-java-discovery` |
| instance-settings | `settings` | `worker-instance-settings` |
| install | `install` | `worker-install` |
| modrinth | `content` | `worker-modrinth` |

`logs::set_level()` replaces the console `EnvFilter` through
`tracing_subscriber::reload`. `FileSinkHandle::set_file_level()` and
`logs::set_file_level()` update the file-only `AtomicU8` without rebuilding
the subscriber.

The file sink installs a panic hook in the process or cdylib that initialized
it. The hook first emits an `axlauncher::panic` error with the payload and
location, then performs a one-second, try-locked flush so both the panic record
and the last queued record reach disk without deadlocking on a logging lock
already held by the panicking thread. The hook skips both steps on the log
writer thread, which cannot service its own flush. A panic hook double-panic is
caught and reported on stderr; it never replaces the original panic hook.
Because worker libraries are separate cdylibs, each library installs its own
hook and flushes its own sink before a panic reaches the C ABI boundary.

Desktop shutdown is ordered: close event admission, drain admitted callbacks,
reap every worker, emit the final lifecycle record, then call
`logs::shutdown()`. A worker normal exit runs the same bounded sink shutdown;
a worker panic is covered by the library's panic-hook flush. Shutdown flushes
pending throttled summaries, closes files, and joins both logging threads.
Repeated calls and the macOS native-quit path are idempotent. A missing log
root, unknown worker kind or subscriber initialization failure is reported on
stderr and does not prevent the worker service from starting.

The host reads each worker's stderr through a bounded line parser. Non-empty
diagnostics are emitted as `axlauncher_worker::stderr` warnings with
`worker_kind` and `worker_pid`, so an unavailable sink or later file failure is
visible in the desktop log even though worker stdout remains protocol-only.
After a worker process exits, the host waits up to one second for that reader
to drain before marking the worker reaped. A reader blocked by an inherited
pipe cannot hold desktop shutdown open indefinitely.

`FileSinkHandle::flush(timeout)` drains previously queued records and reports
whether they were written. It returns false on timeout or I/O failure since
the previous completed flush. `shutdown(timeout)` is idempotent, flushes
pending throttled summaries, closes
files, and joins the writer and cleaner; concurrent callers wait for the one
in-progress shutdown and receive its completed report. Dropping the last
handle repeats the shutdown with a bounded default. A timed-out shutdown
reports `timed_out` instead of blocking process exit. A hard kill, `abort` or
power loss can still lose the tail of a record because the sink does not
`fsync` every line.

Identical events within one second are deduplicated by module, target, level,
message, structured fields and span identity; the first record plus a
suppressed-count summary are written. A full 256-entry throttle map evicts
expired or oldest entries, emitting any pending summary, so storm protection
keeps working. The queue is bounded (default 4096); a full queue increments
`dropped_queue_full`, and I/O failures increment `dropped_io`. Writer panics
are caught per command behind a `dead` flag, and internal errors go to stderr
at most once rather than through `tracing`. JSON lines always include
`timestamp`, `level`, `target`, `module`, `process`, `pid`, `message`, `fields`
and span/trace fields; nested spans carry the nearest ancestor trace context.
Text lines escape backslashes, control characters and Unicode line separators,
so they stay ANSI-free, and order fields deterministically.

## Metrics

`Metrics::global()` is the desktop process registry. Tests create isolated
registries with `Metrics::default()`. The event bus and UI subscriptions cache
handles, so the hot path does not take a registry lock. Histograms use fixed
duration buckets and an explicit overflow count.

Metrics never carry labels with user data. Per-reason and per-stage values are
separate metric names in `axlauncher_observability::metric`.

Each file sink caches its metric handles at construction, so record admission
does not take the global registry lock. The names are:

- `log.records.written`, `log.records.dropped.queue_full`,
  `log.records.dropped.io`, `log.records.throttled` and
  `log.records.rejected_after_shutdown`
- `log.flush.failures` and `log.shutdown.timeouts`
- `log.cleanup.sweeps`, `log.cleanup.scanned`, `log.cleanup.deleted`,
  `log.cleanup.bytes_deleted`, `log.cleanup.errors`,
  `log.cleanup.skipped_active`, `log.cleanup.skipped_locked`,
  `log.cleanup.skipped_symlink`, `log.cleanup.skipped_nested`,
  `log.cleanup.skipped_unknown`, `log.cleanup.skipped_recent`,
  `log.cleanup.skipped_future`, `log.cleanup.skipped_changed` and
  `log.cleanup.root_rejected`

Worker metrics remain process-local, like every other worker metric. They do
not cross the IPC boundary.

## Hooks and decorators

`HookRegistry` accepts `Hook` values. `Hook::event` observes dispatched events;
`Hook::operation` observes bounded operations. A panicking hook is isolated,
counted in `observability.hook.failures`, and reported once as a typed
`InstrumentationEvent` in the system scope. A hook cannot change a dispatch
decision or a business result.

`Registration::with_observer` decorates one pre-hook, handler or post-hook with
`CallbackObserver` timing. Core attaches the observer to every registration
made through `DesktopEvents`, so panel subscriptions and domain handlers share
the same timing and outcome metrics. The decorator is a compile-time type
operation, not an inventory of callbacks.

## Coverage matrix

| Boundary | Typed events | Logs and spans | Metrics | Deliberate omission |
| --- | --- | --- | --- | --- |
| Desktop bootstrap and shutdown | `LifecycleEvent`, `InstrumentationEvent` | `desktop.lifecycle`, `desktop.shutdown` | `desktop.lifecycle.stage`, `desktop.shutdown` | Per-stage latency is not tracked; stage ordering is the useful signal. |
| Event admission and dispatch | Existing typed payloads | `event.dispatch`, `event.callback` | admitted, rejected by reason, queued, active scopes, dispatch and callback duration, callback failure and retry | Payloads are never logged. Rejections are counted, not retried. |
| Event handlers and hooks | `InstrumentationEvent` for hook panic | Callback spans and hook operation observations | callback duration/failure/retry, hook failures, sink failures | A hook panic is isolated; it does not publish one event per occurrence. |
| Embedded worker lifecycle | `WorkerEvent` | `worker.lifecycle` log fields and the worker's fixed-module daily file | spawn, ready, busy, idle, drain, clean/dirty reap, crash | Worker stderr is bounded and forwarded as host warnings; worker stdout remains protocol-only. |
| Worker IPC | Existing request/reply types | `worker.request`, `worker.reply` trace fields | request duration in the settings client | Every worker method is not wrapped individually; the shared service owns the transport. |
| Install | `InstallEvent`, `InstallTerminal` | `install` operation span | started, ready, failed, cancelled, duration | Game and Java file counts are sampled at 250 ms. Processor phases and terminal outcomes have their own updates. |
| Launch | `LaunchEvent`, `LaunchTerminal` | `launch` operation span | started, exited, failed, cancelled, duration | Session and account credentials never enter a payload or span. |
| Accounts | `AccountCommitted`, `AccountSessionApplied`, `AccountRequestSettled` | `account.change`, `account.sign_in`, `account.resolve` | requests, commits, failures | Snapshots remain request-private. |
| Instances and settings | `InstanceCommitted`, `InstanceSessionApplied` | `instance committed`, `storage.write_atomic` | instance commits, storage commits/failures/duration | Pure validation and formatting helpers publish nothing. |
| Storage | None | `storage.write_atomic`, atomic-file commit | storage commits/failures/duration at the instance boundary | File paths are omitted from logs. |
| Metadata network clients | None | `network.fetch`, `network.metadata`, `network.auth`, `network.download` | requests, failures, duration | URLs are reduced to host and port; bodies and headers are not logged. |
| Downloads | Per-request byte samples and `TransferStats` | `download.file` | files, failures, expected bytes, duration, active connections, connection limit, received bytes | Transfer samples are throttled. |
| Download tasks | `DownloadTasksChanged` | `download.task` | `download.tasks.started`, `download.tasks.completed`, `download.tasks.failed`, `download.tasks.cancelled` | The event carries the read-model revision. Task details and file counters stay in memory. |
| Java discovery | Existing Java request events | `java.discovery` | runs, failures, candidates, duration, provisioned runtimes | Candidate paths are not logged. |
| Frontend subscriptions | Existing committed events | Callback spans | delivered, coalesced, dropped | Rendering and pure UI state are not instrumented. |
| File logging | None | Flat daily files under `DataPath::Logs` | written, dropped, throttled, flush timeout, shutdown timeout and cleaner counters | No UI controls, compression, size cap or recursive scan. |
| Host entry | None | Main/worker initialization, worker reap ordering and panic-hook flush | logging metrics above | A logging initialization failure is reported to stderr and does not prevent startup. |

## Failure isolation

Event observer and callback observer panics are caught by the bus. Hook panics
are caught by `HookRegistry`. Metric recording is infallible. A failed
diagnostic publication does not change dispatch, install, launch or shutdown.
`InstrumentationEvent` is published once per `(kind, subject)` so a repeated
hook failure cannot create an event storm.
