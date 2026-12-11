// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_ui::{AnyElement, Context, IntoElement, QuietTabs, Window};

use super::{Discover, Output, ProjectOutput, ProjectSummary, muted, provider_label};
use crate::discover::Mode;

impl Discover {
    pub(super) fn render_project_sources(
        &self,
        output: &ProjectOutput,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let Some(other) = &output.counterpart else {
            return muted(Self::source_tab_label(&output.project), cx).into_any_element();
        };
        let current = &output.project;
        let selected = usize::from(current.source > other.source);
        let mut sources = [current, other];
        sources.sort_by_key(|project| project.source);
        let tabs = sources.into_iter().fold(
            QuietTabs::segmented("catalog-project-source"),
            |tabs, project| tabs.tab(None, Self::source_tab_label(project)),
        );
        tabs.selected_index(selected)
            .on_change(cx.listener(Self::select_project_source))
            .into_any_element()
    }

    fn select_project_source(
        &mut self,
        index: &usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(Output::Project(output)) = &self.output else {
            return;
        };
        let Some(other) = &output.counterpart else {
            return;
        };
        let selected = usize::from(output.project.source > other.source);
        if *index == selected || self.request.is_some() {
            return;
        }
        let (source, key) = (other.source, other.id.clone());
        if self.mode == Mode::Project {
            self.set_project_query(source, &key, window, cx);
        }
        self.project(source, key, window, cx);
    }

    fn source_tab_label(project: &ProjectSummary) -> String {
        let source = provider_label(project.source);
        project.downloads.map_or_else(
            || source.to_owned(),
            |downloads| format!("{source} · {downloads}"),
        )
    }
}
