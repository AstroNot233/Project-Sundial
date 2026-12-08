// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Localized project names, categories and metadata shown in Discover.

use axlauncher_core::desktop::{content_catalog::ProjectSummary, settings::LauncherLanguage};
use axlauncher_ui::App;
use jiff::{SignedDuration, Timestamp};

use crate::i18n::{interpolate, language, tr};

/// The project name in the launcher language, when the index knows one.
pub(super) fn primary_name<'a>(project: &'a ProjectSummary, cx: &App) -> &'a str {
    match language(cx) {
        LauncherLanguage::English => project.name_en.as_deref(),
        LauncherLanguage::SimplifiedChinese => project.name_zh.as_deref(),
    }
    .unwrap_or(&project.name)
}

/// Category tags shown on one row before the rest are left out.
const MAX_CATEGORIES: usize = 2;
const SECONDS_PER_DAY: i64 = 86_400;
const DAYS_PER_WEEK: i64 = 7;
const DAYS_PER_MONTH: i64 = 30;
const DAYS_PER_YEAR: i64 = 365;

/// Loader slugs Modrinth lists among display categories; the source tag and
/// instance filter already say this.
const LOADERS: [&str; 8] = [
    "fabric",
    "forge",
    "neoforge",
    "quilt",
    "liteloader",
    "rift",
    "iris",
    "optifine",
];

/// Localized category labels in catalog order, skipping loader slugs.
pub(super) fn category_labels(categories: &[String], cx: &App) -> Vec<String> {
    categories
        .iter()
        .filter(|category| !LOADERS.contains(&category.as_str()))
        .take(MAX_CATEGORIES)
        .map(|category| {
            category_key(category).map_or_else(|| category.clone(), |key| tr(cx, key).to_owned())
        })
        .collect()
}

fn category_key(slug: &str) -> Option<&'static str> {
    Some(match slug {
        "adventure" => "discover.category.adventure",
        "cursed" => "discover.category.cursed",
        "decoration" => "discover.category.decoration",
        "economy" => "discover.category.economy",
        "equipment" => "discover.category.equipment",
        "food" => "discover.category.food",
        "game-mechanics" => "discover.category.game-mechanics",
        "library" => "discover.category.library",
        "magic" => "discover.category.magic",
        "management" => "discover.category.management",
        "minigame" => "discover.category.minigame",
        "mobs" => "discover.category.mobs",
        "optimization" => "discover.category.optimization",
        "social" => "discover.category.social",
        "storage" => "discover.category.storage",
        "technology" => "discover.category.technology",
        "transportation" => "discover.category.transportation",
        "utility" => "discover.category.utility",
        "worldgen" => "discover.category.worldgen",
        _ => return None,
    })
}

/// A download count in the compact form the catalog rows use, such as 64.2M.
pub(super) fn compact_count(count: u64) -> String {
    const STEPS: [(u64, &str); 3] = [(1_000_000_000, "B"), (1_000_000, "M"), (1_000, "K")];
    let Some((step, suffix)) = STEPS.into_iter().find(|(step, _)| count >= *step) else {
        return count.to_string();
    };
    let tenths = count / (step / 10);
    format!("{}.{}{suffix}", tenths / 10, tenths % 10)
}

/// How long ago a project changed, in the largest whole unit.
pub(super) fn updated_ago(updated: &str, cx: &App) -> Option<String> {
    let updated: Timestamp = updated.parse().ok()?;
    let age = Timestamp::now().duration_since(updated);
    Some(age_label(age, cx))
}

fn age_label(age: SignedDuration, cx: &App) -> String {
    let days = age.as_secs().max(0) / SECONDS_PER_DAY;
    let (key, count) = match days {
        0 => return tr(cx, "discover.updated-today").to_owned(),
        days if days < DAYS_PER_WEEK => ("discover.updated-days", days),
        days if days < DAYS_PER_MONTH => ("discover.updated-weeks", days / DAYS_PER_WEEK),
        days if days < DAYS_PER_YEAR => ("discover.updated-months", days / DAYS_PER_MONTH),
        days => ("discover.updated-years", days / DAYS_PER_YEAR),
    };
    interpolate(tr(cx, key), &[("count", &count.to_string())])
}
