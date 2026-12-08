// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

#[path = "view/manual.rs"]
mod manual;
#[path = "view/options_list.rs"]
pub(crate) mod options_list;
#[path = "view/progress.rs"]
mod progress;

pub(crate) use manual::ManualDownloads;
pub(crate) use progress::{Progress, mib_number};
