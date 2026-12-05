// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use futures::poll;

use super::*;

#[tokio::test]
async fn a_ready_game_request_gets_a_turn_ahead_of_the_modpack_backlog() {
    let slots = Connections::new(NonZeroUsize::MIN);
    let occupied = slots.acquire(Lane::Modpack).await;
    let mut pack = Box::pin(slots.acquire(Lane::Modpack));
    let mut more_pack = Box::pin(slots.acquire(Lane::Modpack));
    let mut game = Box::pin(slots.acquire(Lane::Regular));
    let mut more_game = Box::pin(slots.acquire(Lane::Regular));
    assert!(poll!(&mut pack).is_pending());
    assert!(poll!(&mut more_pack).is_pending());
    assert!(poll!(&mut game).is_pending());
    assert!(poll!(&mut more_game).is_pending());
    drop(occupied);

    assert!(poll!(&mut pack).is_pending());
    let game = game.await;
    assert_eq!(slots.usage(), (1, 1));
    drop(game);
    assert!(poll!(&mut more_game).is_pending());
    drop(pack.await);
    drop(more_game.await);
    drop(more_pack.await);
}

#[tokio::test]
async fn cancelling_the_preferred_waiter_releases_its_turn() {
    let slots = Connections::new(NonZeroUsize::MIN);
    let occupied = slots.acquire(Lane::Modpack).await;
    let mut game = Box::pin(slots.acquire(Lane::Regular));
    let mut pack = Box::pin(slots.acquire(Lane::Modpack));
    assert!(poll!(&mut game).is_pending());
    assert!(poll!(&mut pack).is_pending());
    drop(occupied);
    assert!(poll!(&mut pack).is_pending());
    drop(game);
    drop(pack.await);
    assert_eq!(slots.usage(), (0, 1));
}
