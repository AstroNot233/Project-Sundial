// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_content_index::Sha1;
use axlauncher_domain::pack::{PackLock, PackPath};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackOwnership {
    User,
    Pack,
    Modified,
}

impl PackOwnership {
    pub fn from_lock(lock: Option<&PackLock>, enabled_path: &str, sha1: Option<&Sha1>) -> Self {
        let Some(file) = lock.and_then(|lock| {
            PackPath::parse(enabled_path)
                .ok()
                .and_then(|path| lock.files.get(&path))
        }) else {
            return Self::User;
        };
        if sha1.is_some_and(|hash| !hash.to_string().eq_ignore_ascii_case(&file.sha1)) {
            return Self::Modified;
        }
        Self::Pack
    }

    pub fn is_locked(self) -> bool {
        self != Self::User
    }
}

impl super::ContentEntry {
    pub fn apply_pack_lock(&mut self, lock: Option<&PackLock>, enabled_path: &str) {
        self.pack = PackOwnership::from_lock(lock, enabled_path, self.sha1.as_ref());
        if self.pack.is_locked() {
            self.update = super::UpdateState::NotApplicable;
        }
    }
}
