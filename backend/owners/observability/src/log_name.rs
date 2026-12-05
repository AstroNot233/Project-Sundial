// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use jiff::civil::Date;

pub(crate) const MAIN_PREFIX: &str = "main";
pub(crate) const WORKER_PREFIX: &str = "worker-";
const LOG_SUFFIX: &str = ".log";
const DATE_LENGTH: usize = 10;

/// Keeps a worker kind usable as one file-name component on every platform.
pub(crate) const MAX_WORKER_KIND_LENGTH: usize = 48;

/// True for a nonempty lowercase worker kind with no path separators.
pub(crate) fn valid_worker_kind(kind: &str) -> bool {
    !kind.is_empty()
        && kind.len() <= MAX_WORKER_KIND_LENGTH
        && kind.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

/// The daily file name inside one module directory.
pub(crate) fn daily_file_name(process_prefix: &str, date: Date) -> String {
    format!("{process_prefix}-{date}{LOG_SUFFIX}")
}

/// Recognizes daily names the writer can produce, including real calendar dates.
pub(crate) fn parse_log_file_name(name: &str) -> Option<(&str, Date)> {
    let stem = name.strip_suffix(LOG_SUFFIX)?;
    let (prefix, date) = stem.split_at_checked(stem.len().checked_sub(DATE_LENGTH)?)?;
    let prefix = prefix.strip_suffix('-')?;
    if prefix != MAIN_PREFIX
        && !prefix
            .strip_prefix(WORKER_PREFIX)
            .is_some_and(valid_worker_kind)
    {
        return None;
    }
    Some((prefix, parse_date(date)?))
}

fn parse_date(text: &str) -> Option<Date> {
    let mut parts = text.split('-');
    let (Some(year), Some(month), Some(day), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    if year.len() != 4
        || month.len() != 2
        || day.len() != 2
        || ![year, month, day]
            .iter()
            .all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    Date::new(year.parse().ok()?, month.parse().ok()?, day.parse().ok()?).ok()
}
