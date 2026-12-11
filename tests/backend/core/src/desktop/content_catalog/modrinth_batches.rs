// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[tokio::test]
async fn batches_join_partial_matches_in_input_order_without_empty_requests() {
    let limit = Batch::<u32>::LIMIT;
    let items: Vec<_> = (0..(2 * limit + 1)).collect();
    let mut requests = Vec::new();
    let results: Vec<_> = collect_batches(&items, async |batch| {
        requests.push(batch.items().len());
        Ok(batch
            .items()
            .iter()
            .copied()
            .filter(|item| item % 2 == 0)
            .collect::<Vec<_>>())
    })
    .await
    .unwrap();
    assert_eq!(requests, [limit, limit, 1]);
    assert_eq!(results, items.into_iter().step_by(2).collect::<Vec<_>>());

    let results: Vec<u32> =
        collect_batches(&[] as &[u32], async |_| -> Result<Vec<u32>, CatalogError> {
            panic!("empty input must not call Modrinth")
        })
        .await
        .unwrap();
    assert!(results.is_empty());
}

#[tokio::test]
async fn a_failed_batch_stops_following_lookups_and_discards_partial_results() {
    let items = vec![1; 3 * Batch::<u32>::LIMIT];
    let mut requests = 0;
    let result: Result<BTreeMap<_, _>, _> = collect_batches(&items, async |_| {
        requests += 1;
        (requests != 2)
            .then_some([(requests, "matched")])
            .ok_or(CatalogError::Timeout)
    })
    .await;
    assert_eq!(result.unwrap_err(), CatalogError::Timeout);
    assert_eq!(requests, 2);
}
