use tokio::sync::Notify;

use super::*;

#[tokio::test]
async fn cancellation_and_finalization_have_one_winner() {
    let recording = Recording::with_gate(Some((Notify::new(), Notify::new())));
    let (started, release) = recording.commit_gate.as_ref().unwrap();
    let backend = backend();
    let pipeline = Pipeline::builder(&backend, Arc::clone(&recording))
        .handler(
            CallbackOptions::new("handler", 0, Duration::from_secs(1)),
            Ordered {
                priority: 5,
                stop: false,
                seen: Arc::default(),
            },
        )
        .build();
    let cancel_first = Cancellation::default();
    cancel_first.cancel();
    let command = EventEnvelope::new(EventScope::System, EventOrigin::User, Sample(1));
    assert_eq!(
        pipeline.submit_cancellable(command, cancel_first).await,
        Err(Failure::Command)
    );
    assert_eq!(Recording::count(&recording.committed), 0);
    assert_eq!(Recording::count(&recording.published), 1);

    let finalize_first = Cancellation::default();
    let command = EventEnvelope::new(EventScope::System, EventOrigin::User, Sample(2));
    let reply = pipeline.submit_cancellable(command, finalize_first.clone());
    tokio::time::timeout(Duration::from_secs(1), started.notified())
        .await
        .unwrap();
    finalize_first.cancel();
    assert!(!finalize_first.is_cancelled());
    release.notify_one();
    assert_eq!(reply.await, Ok(5));
    assert_eq!(Recording::count(&recording.committed), 1);
    assert_eq!(Recording::count(&recording.published), 2);
}
