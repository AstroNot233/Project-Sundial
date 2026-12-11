// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{App, Context, Window};

use super::{Discover, Mode, Provider, SearchScope, provider_label, tr};

pub(super) const SCOPES: [SearchScope; 4] = [
    SearchScope::All,
    SearchScope::Only(Provider::Modrinth),
    SearchScope::Only(Provider::CurseForge),
    SearchScope::Only(Provider::BbsMc),
];
const MODES: [Mode; 3] = [Mode::Search, Mode::Project, Mode::Match];

impl Discover {
    pub(super) fn select_scope(
        &mut self,
        index: &usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(&scope) = SCOPES
            .get(*index)
            .filter(|&&scope| scope != self.lookup_scope() && self.supports_scope(scope))
        else {
            return;
        };
        self.set_scope(scope, window, cx);
        if !self.modes().contains(&self.mode) {
            self.mode = Mode::Search;
        }
        self.clear_results(cx);
        if self.mode == Mode::Search {
            self.submit(window, cx);
        }
    }

    pub(super) fn select_mode(
        &mut self,
        index: &usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(&mode) = self.modes().get(*index).filter(|&&mode| mode != self.mode) else {
            return;
        };
        let previous_scope = self.lookup_scope();
        self.mode = mode;
        self.project_scope = None;
        if self.lookup_scope() != previous_scope {
            self.refresh_kind_picker(window, cx);
        }
        self.clear_results(cx);
    }

    pub(super) fn modes(&self) -> &[Mode] {
        if self.lookup_scope() == SearchScope::Only(Provider::BbsMc) {
            &MODES[..2]
        } else {
            &MODES
        }
    }

    pub(super) fn supports_scope(&self, scope: SearchScope) -> bool {
        self.instance_search().is_none() || scope != SearchScope::Only(Provider::BbsMc)
    }
}

pub(super) fn scope_label(scope: SearchScope, cx: &App) -> &'static str {
    match scope {
        SearchScope::All => tr(cx, "discover.source.all"),
        SearchScope::Only(provider) => provider_label(provider),
    }
}
