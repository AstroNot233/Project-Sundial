// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{
    hash::{BuildHasher, RandomState},
    sync::OnceLock,
};

use uuid::Uuid;

/// The stable identity of an instance within the launcher's settings.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum InstanceKey {
    Profile(Uuid),
    Minecraft { root: Uuid, folder: String },
}

/// A nonpersistent instance identifier suitable for desktop events.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub struct InstanceId(u64);

impl InstanceId {
    pub fn from_profile(id: &str) -> Option<Self> {
        Uuid::try_parse(id)
            .ok()
            .map(|id| InstanceKey::Profile(id).id())
    }
}

impl InstanceKey {
    pub fn id(&self) -> InstanceId {
        static KEYS: OnceLock<RandomState> = OnceLock::new();
        InstanceId(KEYS.get_or_init(RandomState::new).hash_one(self))
    }
}
