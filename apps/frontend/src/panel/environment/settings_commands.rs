// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Asynchronous settings submission through the frontend scheduler role.

mod state;

use axlauncher_scheduler::UiKey;

pub(in crate::panel) const ENVIRONMENT: UiKey = "settings.environment";
pub(in crate::panel) const LAUNCHER_LANGUAGE: UiKey = "settings.launcher-language";
