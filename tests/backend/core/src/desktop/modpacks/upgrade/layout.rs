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
