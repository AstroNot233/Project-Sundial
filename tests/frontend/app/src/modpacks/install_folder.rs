// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn folder_suggestions_reserve_case_insensitive_names() {
    let taken = BTreeSet::from(["pack".to_owned(), "pack (2)".to_owned()]);
    assert_eq!(suggest_folder("Other", &taken), "Other");
    assert_eq!(suggest_folder("Pack", &taken), "Pack (3)");
}
