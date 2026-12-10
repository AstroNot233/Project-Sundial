// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;

#[test]
fn only_game_window_classes_are_accepted() {
    assert!(game_class("GLFW30"));
    assert!(game_class("LWJGL"));
    assert!(!game_class("SunAwtFrame"));
    assert!(!game_class("ConsoleWindowClass"));
}

#[test]
fn loader_splashes_do_not_imply_game_readiness() {
    assert!(is_loader_window("FML early loading window"));
    assert!(is_loader_window("Quilt Loader"));
    assert!(!is_loader_window("Minecraft 1.21"));
}
