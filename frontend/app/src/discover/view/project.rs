// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::{content_catalog::ProjectSummary, settings::LauncherLanguage};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{ActiveTheme, App, IntoElement, Label, v_flex};

use super::muted;
use crate::i18n::language;

pub(super) fn project_heading(project: &ProjectSummary, cx: &App) -> impl IntoElement + use<> {
    let identity = project.slug.as_ref().map_or_else(
        || project.id.clone(),
        |slug| format!("{} · {slug}", project.id),
    );
    v_flex()
        .min_w_0()
        .gap_1()
        .child(Label::new(primary_name(project, cx).to_owned()).text_sm())
        .children(bilingual_name(project, cx))
        .child(muted(identity, cx))
        .when(!project.summary.is_empty(), |header| {
            header.child(muted(project.summary.clone(), cx))
        })
}

fn bilingual_name(project: &ProjectSummary, cx: &App) -> Option<Label> {
    let primary = primary_name(project, cx);
    let secondary = [
        project.name_zh.as_deref(),
        project.name_en.as_deref(),
        Some(&project.name),
    ]
    .into_iter()
    .flatten()
    .find(|name| *name != primary)?;
    (!secondary.is_empty()).then(|| {
        Label::new(secondary.to_owned())
            .text_sm()
            .text_color(cx.theme().muted_foreground)
    })
}

/// The project name in the launcher language, when the index knows one.
pub(in crate::discover) fn primary_name<'a>(project: &'a ProjectSummary, cx: &App) -> &'a str {
    match language(cx) {
        LauncherLanguage::English => project.name_en.as_deref(),
        LauncherLanguage::SimplifiedChinese => project.name_zh.as_deref(),
    }
    .unwrap_or(&project.name)
}
