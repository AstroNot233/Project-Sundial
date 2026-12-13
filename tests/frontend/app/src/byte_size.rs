// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn byte_counts_use_the_largest_binary_unit_below_them() {
    assert_eq!(byte_size(0), "0 B");
    assert_eq!(byte_size(1023), "1023 B");
    assert_eq!(byte_size(1536), "1.5 KiB");
    assert_eq!(byte_size(5 * 1024 * 1024), "5.0 MiB");
    assert_eq!(byte_size(3 * 1024 * 1024 * 1024), "3.0 GiB");
    assert_eq!(byte_size(4096 * 1024 * 1024 * 1024), "4096.0 GiB");
}
