// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use jiff::civil::Date;

/// The daily file name inside one module directory.
pub(super) fn daily_file_name(process_prefix: &str, date: Date) -> String {
    format!("{process_prefix}-{date}.log")
}
