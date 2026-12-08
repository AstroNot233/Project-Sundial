// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::ModpackOptionView;
use axlauncher_domain::pack::PackPath;
use axlauncher_modpack::upgrade::Resolution;
use axlauncher_state::profile::Game;
use std::collections::{BTreeMap, BTreeSet};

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
    pub(in crate::desktop::modpacks) group: PackReviewGroup,
    pub(in crate::desktop::modpacks) path: String,
    pub(in crate::desktop::modpacks) previous: Option<String>,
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
    pub(in crate::desktop::modpacks) rows: Vec<PackReviewRow>,
    pub(in crate::desktop::modpacks) game: Option<PackGameChange>,
    pub(in crate::desktop::modpacks) current: String,
    pub(in crate::desktop::modpacks) target: String,
    pub(in crate::desktop::modpacks) unchanged: usize,
    pub(in crate::desktop::modpacks) options: Vec<ModpackOptionView>,
    pub(in crate::desktop::modpacks) selected: BTreeSet<String>,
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
    backup: BackupPolicy,
}

#[derive(Clone)]
enum BackupPolicy {
    Keep,
    Recycle,
}

impl Default for ReviewDecision {
    fn default() -> Self {
        Self {
            use_pack: BTreeSet::new(),
            keep_incompatible: BTreeSet::new(),
            backup: BackupPolicy::Keep,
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
        matches!(self.backup, BackupPolicy::Keep)
    }
    pub fn set_use_pack(&mut self, path: &str, use_pack: bool) {
        set(&mut self.use_pack, path, use_pack);
    }
    pub fn set_keep_incompatible(&mut self, path: &str, keep: bool) {
        set(&mut self.keep_incompatible, path, keep);
    }
    pub fn set_keep_backup(&mut self, keep: bool) {
        self.backup = if keep {
            BackupPolicy::Keep
        } else {
            BackupPolicy::Recycle
        };
    }

    pub(in crate::desktop::modpacks) fn resolutions(&self) -> BTreeMap<PackPath, Resolution> {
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

pub(in crate::desktop::modpacks) fn game_change(
    source: &Game,
    target: &Game,
) -> Option<PackGameChange> {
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
