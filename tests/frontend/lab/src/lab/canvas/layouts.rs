use super::*;

fn marker(x: i32) -> Marker {
    Marker {
        kind: Feature::Stronghold,
        at: [x, 0],
        ship: None,
    }
}

#[test]
fn layout_cache_keeps_nearby_results_and_only_the_running_request() {
    let (near, far, running) = (marker(0), marker(1000), marker(2000));
    let mut layouts = MapLayouts::default();
    layouts.entries.extend([
        (near, Entry::Failed),
        (far, Entry::Failed),
        (running, Entry::Pending),
    ]);
    layouts.retain_nearby(&[near]);
    assert!(layouts.entries.contains_key(&near));
    assert!(!layouts.entries.contains_key(&far));
    assert!(layouts.entries.contains_key(&running));
    layouts.entries.insert(running, Entry::Failed);
    layouts.retain_nearby(&[]);
    assert!(layouts.entries.is_empty());
}
