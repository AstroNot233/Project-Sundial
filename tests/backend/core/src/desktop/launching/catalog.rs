// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[tokio::test]
async fn dropping_a_catalog_query_stops_the_provider_future() {
    let (start, started) = tokio::sync::oneshot::channel();
    let (alive, stopped) = tokio::sync::oneshot::channel::<()>();
    let query = tokio::spawn(blocking_catalog(move || async move {
        let _alive = alive;
        start.send(()).unwrap();
        std::future::pending::<Result<(), String>>().await
    }));
    started.await.unwrap();
    query.abort();
    let completion = tokio::time::timeout(Duration::from_secs(5), stopped).await;
    assert!(completion.unwrap().is_err());
}
