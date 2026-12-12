// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{Context, Window};

use super::{Discover, Output, PageCursor, Query};

impl Discover {
    pub(in crate::discover) fn page(
        &mut self,
        cursor: Option<PageCursor>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let query = match &self.output {
            Some(Output::Search {
                term, kind, order, ..
            }) => Query::Search {
                scope: self.scope,
                target: None,
                term: term.clone(),
                kind: *kind,
                order: *order,
                cursor,
            },
            Some(Output::Project(project)) => Query::Versions {
                provider: project.project.source,
                project_id: project.project.id.clone(),
                cursor,
            },
            _ => return,
        };
        self.start(query, window, cx);
    }
}
