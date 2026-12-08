// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::ReviewedUpgrade;
use crate::desktop::modpacks::{
    ModpackOptionView, PackGameChange, PackReviewGroup, PackReviewRow, PackUpgradeReview,
};
use axlauncher_domain::pack::PackLink;
use axlauncher_modpack::upgrade::FileAction;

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
            FileAction::KeepMissing => continue,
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
