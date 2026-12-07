use axlauncher_core::desktop::settings::{SettingsCommandError, SettingsRequest, ThemeChoice};

use super::*;

pub(super) fn assert_shared_settings_lane(fixture: &Fixture, client: &SettingsClient) {
    let root = fixture.data.path(DataPath::Root);
    let lock = Document::Settings.lock(root).unwrap();
    let theme = client.submit(SettingsRequest::Theme(ThemeChoice::Light));
    let (heap, _) =
        client.submit_global_heap(MemoryAllocation::Automatic, GlobalHeap::ManualMib(16));
    let locale = client.submit(SettingsRequest::DefaultGameLanguage("ja_jp".into()));
    drop(lock);

    let locale = run(locale).unwrap().unwrap();
    let heap = run(heap).unwrap().unwrap();
    let theme = run(theme).unwrap().unwrap();
    assert_eq!(heap.payload().snapshot().theme(), ThemeChoice::Light);
    assert_eq!(heap.payload().snapshot().memory(), allocation(16));
    for (version, commit) in [(1, theme), (2, heap), (3, locale)] {
        assert_eq!(commit.metadata().state_version.unwrap().get(), version);
    }
    let saved = state::load_settings(root).unwrap().data;
    assert_eq!(saved.default_game_language(), "ja_jp");
    assert_eq!(saved.theme(), ThemeChoice::Light);
    assert_eq!(saved.memory(), allocation(16));
}

pub(super) fn assert_no_op_and_rejections_leave_the_document_unchanged(
    fixture: &Fixture,
    client: &SettingsClient,
) {
    let path = Document::Settings.path(fixture.data.path(DataPath::Root));
    let before = fs::read(&path).unwrap();
    let (same, _) = client.submit_global_heap(allocation(16), GlobalHeap::ManualMib(16));
    assert!(run(same).unwrap().is_none());
    let (stale, _) =
        client.submit_global_heap(MemoryAllocation::Automatic, GlobalHeap::ManualMib(16));
    assert!(matches!(
        run(stale),
        Err(SettingsCommandError::Settings(
            state::SettingsError::ChangedMemory
        ))
    ));
    let (invalid, _) = client.submit_global_heap(allocation(16), GlobalHeap::ManualMib(15));
    assert!(matches!(
        run(invalid),
        Err(SettingsCommandError::HeapEdit(EditError::InvalidHeap))
    ));
    assert_eq!(fs::read(path).unwrap(), before);
    let (reset, _) = client.submit_global_heap(allocation(16), GlobalHeap::Automatic);
    let commit = run(reset).unwrap().unwrap();
    assert_eq!(commit.metadata().state_version.unwrap().get(), 4);
    assert_eq!(
        commit.payload().snapshot().memory(),
        MemoryAllocation::Automatic
    );
}
