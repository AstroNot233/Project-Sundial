// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

const NAMES: &str = concat!(
    "zh\ten\tabbr\ttags\tprojects\tpairs\n",
    "机械动力\tCreate\tＣＲ\t机械|自动化\tcurseforge:100|modrinth:Create\tCreate:100:curated\n",
    "机械动力附属\tCreate Addon\tCA\t机械\tmodrinth:Addon\t\n",
    "示例工具\tSample Tool\tST\t机械动力\tmodrinth:Sample\t\n",
);

#[test]
fn search_orders_exact_abbreviations_names_prefixes_tags_and_substrings() {
    let index = NameIndex::from_tsv(NAMES).unwrap();
    let results = index.search("c-r", Some(Platform::Modrinth));
    assert_eq!(results[0].tier(), Tier::Abbreviation);
    assert_eq!(results[0].names().en(), Some("Create"));
    let results = index.search("机械动力", Some(Platform::Modrinth));
    assert_eq!(
        results.iter().map(|item| item.tier()).collect::<Vec<_>>(),
        [Tier::Name, Tier::ChinesePrefix, Tier::Tag]
    );
    assert_eq!(index.suggest("addon", None, 1)[0].tier(), Tier::Contains);
    assert_eq!(
        index.segment("CR自动化 机械动力"),
        ["CR", "自动化", "机械动力"]
    );
}

#[test]
fn paired_projects_share_names_and_keep_their_provider_ids() {
    let index = NameIndex::from_tsv(NAMES).unwrap();
    let modern = ProjectRef::new(Platform::Modrinth, "Create");
    let forge = ProjectRef::new(Platform::CurseForge, 100);
    assert_eq!(index.counterparts(&modern).collect::<Vec<_>>(), [&forge]);
    assert_eq!(index.names(&modern), index.names(&forge));
    assert!(NameIndex::from_tsv("invalid header").is_err());
    assert_eq!(index.pairs().collect::<Vec<_>>(), [(&modern, &forge)]);
}

#[test]
fn mixed_terms_and_rewrites_use_the_same_index() {
    let index = NameIndex::from_tsv(NAMES).unwrap();
    let hits = index.search("机械动力 附属", Some(Platform::Modrinth));
    assert_eq!(hits.first().unwrap().project().id(), "Addon");
    assert_eq!(index.rewrite("CR 自动化"), "Create 自动化");
    assert!(NameIndex::embedded().is_ok());
}
