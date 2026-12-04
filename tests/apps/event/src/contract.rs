use super::*;

struct Started;

impl EventPayload for Started {
    const CATEGORY: EventCategory = EventCategory::Boot;
    const PHASE: LifecyclePhase = LifecyclePhase::Started;
    const SCHEMA_VERSION: NonZeroU16 = NonZeroU16::MIN;
}

#[test]
fn caused_events_preserve_correlation_across_scopes() {
    let root = EventEnvelope::new(EventScope::System, EventOrigin::System, Started)
        .with_state_version(NonZeroU64::MIN);
    let worker = EventScope::Worker(Uuid::from_u128(1));
    let child = EventEnvelope::caused_by(worker, EventOrigin::System, Started, root.metadata());
    let version = NonZeroU64::new(3).unwrap();
    let grandchild =
        EventEnvelope::caused_by(worker, EventOrigin::Automation, Started, child.metadata())
            .with_state_version(version);

    let root = root.metadata();
    let child = child.metadata();
    let grandchild = grandchild.metadata();
    assert_eq!(root.kind.category, EventCategory::Boot);
    assert_eq!(root.kind.phase, LifecyclePhase::Started);
    assert_eq!(root.kind.payload_type, type_name::<Started>());
    assert_eq!(root.schema_version, NonZeroU16::MIN);
    assert_eq!(root.state_version, Some(NonZeroU64::MIN));
    assert_eq!(child.state_version, None);
    assert_eq!(grandchild.state_version, Some(version));
    assert_eq!(root.correlation_id, root.id);
    assert_eq!(root.causation_id, None);
    assert_eq!(root.trace.trace_id, root.id.as_uuid());
    assert_eq!(root.trace.parent_span_id, None);
    assert_ne!(child.id, root.id);
    assert_eq!(child.scope, worker);
    assert_eq!(child.correlation_id, root.id);
    assert_eq!(child.causation_id, Some(root.id));
    assert_eq!(child.trace.trace_id, root.trace.trace_id);
    assert_eq!(child.trace.parent_span_id, Some(root.trace.span_id));
    assert_ne!(grandchild.id, child.id);
    assert_eq!(grandchild.correlation_id, root.id);
    assert_eq!(grandchild.causation_id, Some(child.id));
    assert_eq!(grandchild.trace.trace_id, root.trace.trace_id);
    assert_eq!(grandchild.trace.parent_span_id, Some(child.trace.span_id));
    assert_eq!(grandchild.origin, EventOrigin::Automation);
}

#[test]
fn downloads_have_a_dedicated_scope() {
    assert_eq!(EventScope::Downloads.kind(), ScopeKind::Downloads);
    assert_eq!(EventScope::Downloads.kind().as_str(), "Downloads");
    assert_ne!(EventScope::Downloads.kind(), EventScope::System.kind());
}
