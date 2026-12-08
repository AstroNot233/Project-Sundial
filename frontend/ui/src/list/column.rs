// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Column geometry shared by list rows and their column headers.

use super::{ListRowKind, art_size};
use crate::{
    Div, Styled,
    tokens::{self, list},
};

/// A column shared by a row kind and its column header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListColumn {
    /// The leading selection checkbox.
    Select,
    /// The icon well.
    Art,
    /// The title and metadata column that takes the remaining width.
    Primary,
    /// The installed version and file name.
    Version,
    /// The mod loader label.
    Loader,
    /// The Minecraft version in a monospaced face.
    GameVersion,
    /// The trailing actions.
    Actions,
}

impl ListColumn {
    pub(super) fn sized(self, kind: ListRowKind, cell: Div) -> Div {
        match self {
            Self::Select => cell.w(tokens::SWITCH_THUMB).flex_shrink_0(),
            Self::Art => cell.w(art_size(kind)).flex_shrink_0(),
            Self::Primary => cell.flex_1().min_w_0(),
            Self::Version => cell.w(list::VERSION_COLUMN).flex_shrink_1().min_w_0(),
            Self::Loader => cell.w(list::LOADER_COLUMN).flex_shrink_1().min_w_0(),
            Self::GameVersion => cell.w(list::GAME_VERSION_COLUMN).flex_shrink_1().min_w_0(),
            Self::Actions => match kind {
                ListRowKind::Instance => cell.w(list::INSTANCE_ACTIONS).flex_shrink_0(),
                ListRowKind::Content => cell.w(list::CONTENT_ACTIONS).flex_shrink_0(),
                ListRowKind::Resource => cell.flex_shrink_0(),
            },
        }
    }
}
