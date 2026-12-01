// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn the_oldest_pending_item_sets_the_flush_deadline() {
    let start = Instant::now();
    let mut batch = Batcher::new();
    batch.push(1, start);
    batch.push(2, start + Duration::from_millis(999));
    assert!(!batch.ready(start + Duration::from_millis(999)));
    assert!(batch.ready(start + Duration::from_secs(1)));
    assert_eq!(batch.take(), [1, 2]);
}

#[tokio::test]
async fn a_backlog_is_delivered_in_progressive_batches() {
    let (send, mut receive) = mpsc::unbounded_channel();
    for value in 0..130 {
        send.send(value).unwrap();
    }
    drop(send);
    let mut batch = Batcher::new();
    assert_eq!(
        batch.receive(&mut receive).await,
        (0..16).collect::<Vec<_>>()
    );
    assert_eq!(
        batch.receive(&mut receive).await,
        (16..116).collect::<Vec<_>>()
    );
    assert_eq!(
        batch.receive(&mut receive).await,
        (116..130).collect::<Vec<_>>()
    );
    assert!(batch.receive(&mut receive).await.is_empty());
}
