// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn case_and_layout_changes_publish_the_replacement_and_its_lock() {
    for (previous, target) in [
        ("Marker", "marker"),
        ("marker/item", "marker"),
        ("marker", "marker/item"),
    ] {
        let fixture = Fixture::new(game_ready);
        let (entry, _) = original_with_path(&fixture, b"original", previous);
        let (resume, _) = review_with_override(&fixture, &entry, VERSION, target).into_resume();
        let result = fixture.attempt(confirm(resume.unwrap(), ReviewDecision::default()));
        assert!(
            matches!(result.outcome(), ModpackTerminalOutcome::Upgraded { .. }),
            "{:?}",
            result.outcome()
        );
        assert_eq!(fs::read(entry.directory.join(target)).unwrap(), b"bundled");
        let lock = read_pack_lock(&entry.directory).unwrap().unwrap();
        assert_eq!(
            lock.files.into_keys().collect::<Vec<_>>(),
            [PackPath::parse(target).unwrap()]
        );
    }
}

#[test]
fn replacing_a_directory_reports_an_obstruction_and_preserves_unmanaged_files() {
    let fixture = Fixture::new(game_ready);
    let (entry, lock) = original_with_path(&fixture, b"original", "marker/item");
    let user_file = entry.directory.join("marker/local");
    fs::write(&user_file, b"keep").unwrap();
    let (_, result) = prepare_upgrade(&fixture, &entry, VERSION, "marker");
    assert!(
        matches!(result.outcome(), ModpackTerminalOutcome::Failed { reason }
        if reason.contains("overlaps modified or unmanaged instance files"))
    );
    assert_eq!(fs::read(user_file).unwrap(), b"keep");
    assert_eq!(read_pack_lock(&entry.directory).unwrap().unwrap(), lock);
}

#[test]
fn keeping_a_modified_mod_reviews_and_disables_it_after_a_game_change() {
    let fixture = Fixture::new(game_ready);
    let (entry, _) = original_with_path(&fixture, b"modified", "mods/example.jar");
    let result = review_for(&fixture, &entry, "1.21.1");
    let review = result.review().unwrap();
    assert!(review.rows().iter().any(
        |row| row.group() == PackReviewGroup::Incompatible && row.path() == "mods/example.jar"
    ));
    let (resume, _) = result.into_resume();
    let result = fixture.attempt(confirm(resume.unwrap(), ReviewDecision::default()));
    assert!(
        matches!(result.outcome(), ModpackTerminalOutcome::Upgraded { .. }),
        "{:?}",
        result.outcome()
    );
    assert_eq!(
        fs::read(entry.directory.join("mods/example.jar.disabled")).unwrap(),
        b"modified"
    );
}

#[test]
fn a_removed_optional_file_stays_absent_and_tracked_across_upgrades() {
    let fixture = Fixture::new(game_ready);
    let path = "mods/optional.jar";
    let (mut entry, _) = original_with_path(&fixture, b"original", path);
    fs::remove_file(entry.directory.join(path)).unwrap();
    for _ in 0..2 {
        let (_, result) = prepare_selected_upgrade(
            &fixture,
            &entry,
            VERSION,
            "marker",
            BTreeSet::from([path.to_owned()]),
        );
        assert_eq!(result.outcome(), &ModpackTerminalOutcome::NeedsReview);
        let (resume, _) = result.into_resume();
        let result = fixture.attempt(confirm(resume.unwrap(), ReviewDecision::default()));
        assert!(
            matches!(result.outcome(), ModpackTerminalOutcome::Upgraded { .. }),
            "{:?}",
            result.outcome()
        );
        let lock = read_pack_lock(&entry.directory).unwrap().unwrap();
        assert_eq!(
            lock.files
                .get(&PackPath::parse(path).unwrap())
                .unwrap()
                .option
                .as_deref(),
            Some(path)
        );
        assert!(!entry.directory.join(path).exists());
        entry.profile = read(&entry.directory).unwrap().unwrap();
    }
}

#[test]
fn modrinth_hash_identity_pairs_a_renamed_disabled_mod_before_acquisition() {
    let fixture = Fixture::new(game_ready);
    let (entry, _) = original_with_path(&fixture, b"original", "mods/optional-old.jar");
    let path = "mods/optional.jar";
    fs::rename(
        entry.directory.join("mods/optional-old.jar"),
        entry.directory.join("mods/optional-old.jar.disabled"),
    )
    .unwrap();
    let (_, result) = prepare_selected_upgrade(
        &fixture,
        &entry,
        VERSION,
        "marker",
        BTreeSet::from([path.to_owned()]),
    );
    let review = result.review().unwrap();
    assert!(
        review
            .rows()
            .iter()
            .any(|row| row.group() == PackReviewGroup::Update
                && row.path() == path
                && row.previous() == Some("mods/optional-old.jar"))
    );
}
