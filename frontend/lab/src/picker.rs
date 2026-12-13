// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Select options keep their values when translated labels are replaced.

use axlauncher_ui::{Entity, SelectItem, SelectState, SharedString};

pub(super) type Picker<T> = Entity<SelectState<Vec<OptionLabel<T>>>>;

#[derive(Clone)]
pub(super) struct OptionLabel<T> {
    value: T,
    title: SharedString,
}

impl<T> OptionLabel<T> {
    pub(super) fn new(value: T, title: impl Into<SharedString>) -> Self {
        Self {
            value,
            title: title.into(),
        }
    }
}

impl<T: Clone + PartialEq> SelectItem for OptionLabel<T> {
    type Value = T;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}
