// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::{BTreeMap, BTreeSet};

use axlauncher_domain::pack::{PackLink, PackPath};
use axlauncher_modpack::upgrade::{FileAction, Resolution};
use axlauncher_state::profile::{Game, Profile};

use super::ReviewedUpgrade;
use crate::desktop::modpacks::ModpackOptionView;

/// Visible categories in the upgrade review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackReviewGroup {
    Conflict,
    Reinstall,
    ReplaceUser,
    Incompatible,
    Update,
    Add,
    Remove,
}

#[derive(Clone)]
pub struct PackReviewRow {
    group: PackReviewGroup,
    path: String,
    previous: Option<String>,
}

impl PackReviewRow {
    pub fn group(&self) -> PackReviewGroup {
        self.group
    }
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn previous(&self) -> Option<&str> {
        self.previous.as_deref()
    }
}

#[derive(Clone)]
pub struct PackGameChange {
    old_minecraft: String,
    new_minecraft: String,
    old_loader: Option<String>,
    new_loader: Option<String>,
}

impl PackGameChange {
    pub fn minecraft(&self) -> (&str, &str) {
        (&self.old_minecraft, &self.new_minecraft)
    }
    pub fn loaders(&self) -> (Option<&str>, Option<&str>) {
        (self.old_loader.as_deref(), self.new_loader.as_deref())
    }
}

/// The changes calculated for the selected target release and optional files.
#[derive(Clone)]
pub struct PackUpgradeReview {
    rows: Vec<PackReviewRow>,
    game: Option<PackGameChange>,
    current: String,
    target: String,
    unchanged: usize,
    options: Vec<ModpackOptionView>,
    selected: BTreeSet<String>,
}

impl PackUpgradeReview {
    pub fn rows(&self) -> &[PackReviewRow] {
        &self.rows
    }
    pub fn game_change(&self) -> Option<&PackGameChange> {
        self.game.as_ref()
    }
    pub fn versions(&self) -> (&str, &str) {
        (&self.current, &self.target)
    }
    pub fn unchanged(&self) -> usize {
        self.unchanged
    }

    pub fn options(&self) -> (&[ModpackOptionView], &BTreeSet<String>) {
        (&self.options, &self.selected)
    }
}

/// User decisions captured for one reviewed upgrade.
#[derive(Clone)]
pub struct ReviewDecision {
    use_pack: BTreeSet<String>,
    keep_incompatible: BTreeSet<String>,
    keep_backup: bool,
}

impl Default for ReviewDecision {
    fn default() -> Self {
        Self {
            use_pack: BTreeSet::new(),
            keep_incompatible: BTreeSet::new(),
            keep_backup: true,
        }
    }
}

impl ReviewDecision {
    pub fn uses_pack(&self, path: &str) -> bool {
        self.use_pack.contains(path)
    }
    pub fn keeps_incompatible(&self, path: &str) -> bool {
        self.keep_incompatible.contains(path)
    }
    pub fn keeps_backup(&self) -> bool {
        self.keep_backup
    }
    pub fn set_use_pack(&mut self, path: &str, use_pack: bool) {
        set(&mut self.use_pack, path, use_pack);
    }
    pub fn set_keep_incompatible(&mut self, path: &str, keep: bool) {
        set(&mut self.keep_incompatible, path, keep);
    }
    pub fn set_keep_backup(&mut self, keep: bool) {
        self.keep_backup = keep;
    }

    pub(super) fn resolutions(&self) -> BTreeMap<PackPath, Resolution> {
        self.use_pack
            .iter()
            .filter_map(|path| Some((PackPath::parse(path).ok()?, Resolution::UsePack)))
            .collect()
    }
}

fn set(paths: &mut BTreeSet<String>, path: &str, include: bool) {
    if include {
        paths.insert(path.to_owned());
    } else {
        paths.remove(path);
    }
}

pub(super) fn game_change(profile: &Profile, target: &Game) -> Option<PackGameChange> {
    let source = profile.game()?;
    let describe = |game: &Game| {
        game.loader
            .as_ref()
            .filter(|_| !game.is_vanilla())
            .map(|loader| {
                loader.version.as_ref().map_or_else(
                    || loader.kind.clone(),
                    |version| format!("{} {version}", loader.kind),
                )
            })
    };
    let old_loader = describe(source);
    let new_loader = describe(target);
    (source.minecraft != target.minecraft || old_loader != new_loader).then(|| PackGameChange {
        old_minecraft: source.minecraft.clone(),
        new_minecraft: target.minecraft.clone(),
        old_loader,
        new_loader,
    })
}

pub(super) fn build(
    upgrade: &ReviewedUpgrade,
    target: &PackLink,
    options: &[ModpackOptionView],
    game: Option<PackGameChange>,
) -> PackUpgradeReview {
    let mut unchanged = 0;
    let mut rows = Vec::new();
    for row in &upgrade.diff.rows {
        let group = match row.action {
            FileAction::Keep { .. } => {
                unchanged += 1;
                continue;
            }
            FileAction::Conflict(_) => PackReviewGroup::Conflict,
            FileAction::ReinstallMissing => PackReviewGroup::Reinstall,
            FileAction::BackupUserThenInstall => PackReviewGroup::ReplaceUser,
            FileAction::Replace { .. } => PackReviewGroup::Update,
            FileAction::Install => PackReviewGroup::Add,
            FileAction::Delete => PackReviewGroup::Remove,
        };
        let path = if group == PackReviewGroup::Conflict {
            row.previous.as_ref()
        } else {
            row.next.as_ref().or(row.previous.as_ref())
        };
        if let Some(path) = path {
            rows.push(PackReviewRow {
                group,
                path: path.as_str().into(),
                previous: row.previous.as_ref().map(|path| path.as_str().into()),
            });
        }
    }
    rows.extend(upgrade.incompatible.iter().map(|path| PackReviewRow {
        group: PackReviewGroup::Incompatible,
        path: path.clone(),
        previous: None,
    }));
    PackUpgradeReview {
        rows,
        game,
        current: upgrade.target.installed.version_label.clone(),
        target: target.version_label.clone(),
        unchanged,
        options: options.to_vec(),
        selected: target.options.clone(),
    }
}
