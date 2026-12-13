// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn overworld_and_nether_positions_convert_at_one_to_eight() {
    let to_nether = linked_position([-17., 23.], Dimension::Overworld, Dimension::Nether);
    assert_eq!(to_nether, Some([-3., 2.]));
    let back = linked_position([-3., 2.], Dimension::Nether, Dimension::Overworld);
    assert_eq!(back, Some([-24., 16.]));
    assert_eq!(
        linked_position([1., 1.], Dimension::Overworld, Dimension::End),
        None
    );
}
