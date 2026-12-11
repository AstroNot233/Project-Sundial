// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::collections::BTreeSet;

use axlauncher_core::desktop::content::{
    ContentPlan, PlanNoteKind, ProjectRef, Suggestion, UnresolvedReason,
};
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    ActiveTheme, AnyElement, App, Button, ButtonVariants, Checkbox, Context, Disableable,
    ElementId, IntoElement, Label, Pagination, Render, Sizable, Window, WindowExt, h_flex, rems,
    v_flex,
};

use super::{Review, State};
use crate::i18n::{interpolate, tr};

const OPTIONAL_PAGE_SIZE: usize = 8;

impl Render for Review {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex()
            .gap_4()
            .children(self.world_picker(cx))
            .children(self.status(cx))
            .when_some(self.plan.as_ref(), |column, plan| {
                column.child(self.sections(plan, cx))
            })
            .child(self.actions(cx))
    }
}

impl Review {
    fn actions(&self, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let close = Button::new("content-cart-close")
            .label(tr(cx, "content-index.cancel"))
            .disabled(self.state == State::Installing)
            .on_click(|_, window, cx| window.close_dialog(cx));
        h_flex()
            .justify_end()
            .gap_2()
            .child(close)
            .child(self.primary_action(cx))
    }

    fn primary_action(&self, cx: &mut Context<'_, Self>) -> Button {
        if matches!(self.state, State::Failed(_)) {
            return Button::new("content-cart-retry")
                .label(tr(cx, "content-cart.review-again"))
                .primary()
                .on_click(cx.listener(|view, _, window, cx| view.reload(window, cx)));
        }
        let key =
            if self.plan.as_ref().is_some_and(|plan| {
                plan.installs().next().is_none() && plan.enables().next().is_none()
            }) {
                "content-cart.done"
            } else {
                "content-cart.install"
            };
        Button::new("content-cart-install")
            .label(tr(cx, key))
            .primary()
            .disabled(self.ready_plan().is_none())
            .on_click(cx.listener(|view, _, window, cx| view.install(window, cx)))
    }

    fn status(&self, cx: &App) -> Option<Label> {
        let key = match self.state {
            State::Loading => "content-cart.checking",
            State::Installing => "content-cart.creating-task",
            State::Failed(message) => message,
            State::Ready | State::ChooseWorld => return None,
        };
        Some(Label::new(tr(cx, key)).text_sm())
    }

    fn sections(&self, plan: &ContentPlan, cx: &mut Context<'_, Self>) -> impl IntoElement + use<> {
        let total = interpolate(
            tr(cx, "content-cart.total"),
            &[("size", &download_size(plan.total_bytes()))],
        );
        let rows = v_flex()
            .gap_3()
            .children(install_section(plan, cx))
            .children(section(
                "content-cart.enable-group",
                plan.enables().map(|(project, path)| {
                    item_row(path.to_owned(), display_name(plan, project), path, cx)
                }),
                cx,
            ))
            .children(section(
                "content-cart.satisfied-group",
                plan.satisfied().map(|(project, path)| {
                    item_row(path.to_owned(), display_name(plan, project), path, cx)
                }),
                cx,
            ))
            .children(unresolved_section(plan, cx));
        v_flex().gap_3().child(Label::new(total).text_sm()).child(
            rows.children(self.optionals(plan, cx))
                .id("content-cart-changes")
                .max_h(rems(19.0))
                .overflow_y_scroll(),
        )
    }

    fn optionals(&self, plan: &ContentPlan, cx: &mut Context<'_, Self>) -> Option<AnyElement> {
        let pages = optional_pages(plan);
        if pages == 0 {
            return None;
        }
        let rows = plan
            .optional()
            .iter()
            .skip((self.optional_page - 1) * OPTIONAL_PAGE_SIZE)
            .take(OPTIONAL_PAGE_SIZE);
        Some(
            v_flex()
                .gap_1()
                .child(Label::new(tr(cx, "content-cart.optional-group")).text_sm())
                .children(rows.map(|suggestion| self.optional(plan, suggestion, cx)))
                .when(pages > 1, |column| {
                    column.child(
                        Pagination::new("content-cart-option-pages")
                            .current_page(self.optional_page)
                            .total_pages(pages)
                            .on_click(cx.listener(Self::select_optional_page)),
                    )
                })
                .into_any_element(),
        )
    }

    fn select_optional_page(&mut self, page: &usize, _: &mut Window, cx: &mut Context<'_, Self>) {
        self.optional_page = *page;
        cx.notify();
    }

    fn optional(
        &self,
        plan: &ContentPlan,
        suggestion: &Suggestion,
        cx: &Context<'_, Self>,
    ) -> Checkbox {
        let project = suggestion.project.clone();
        let label = display_name(plan, &project).to_owned();
        Checkbox::new(ElementId::Name(project.as_str().to_owned().into()))
            .label(label)
            .small()
            .checked(self.accepted.contains(&project))
            .disabled(self.state == State::Installing)
            .on_click(cx.listener(move |view, checked, window, cx| {
                view.change_optional(project.clone(), *checked, window, cx)
            }))
    }
}

pub(super) fn optional_pages(plan: &ContentPlan) -> usize {
    plan.optional().len().div_ceil(OPTIONAL_PAGE_SIZE)
}

fn display_name<'a>(plan: &'a ContentPlan, project: &'a ProjectRef) -> &'a str {
    plan.project_name(project).unwrap_or(project.as_str())
}

fn section(
    key: &'static str,
    rows: impl Iterator<Item = AnyElement>,
    cx: &App,
) -> Option<AnyElement> {
    let mut rows = rows.peekable();
    rows.peek()?;
    Some(
        v_flex()
            .id(key)
            .gap_1()
            .child(Label::new(tr(cx, key)).text_sm())
            .children(rows)
            .into_any_element(),
    )
}

fn install_section(plan: &ContentPlan, cx: &App) -> Option<AnyElement> {
    section(
        "content-cart.install-group",
        plan.installs().map(|(project, version, _)| {
            let detail = plan
                .notes()
                .iter()
                .filter(|note| &note.project == project)
                .map(|note| match &note.kind {
                    PlanNoteKind::PreRelease => tr(cx, "content-cart.prerelease").to_owned(),
                    PlanNoteKind::PinnedFallback => {
                        tr(cx, "content-cart.pinned-fallback").to_owned()
                    }
                    PlanNoteKind::SourceFallback { .. } => {
                        let source = project
                            .platform()
                            .map(|platform| crate::project_content::provider_label(platform.into()))
                            .unwrap_or_default();
                        crate::i18n::interpolate(
                            tr(cx, "content-cart.source-fallback"),
                            &[("source", source)],
                        )
                    }
                });
            let detail = std::iter::once(version.to_owned())
                .chain(detail)
                .collect::<Vec<_>>()
                .join(tr(cx, "discover.list-separator"));
            item_row(
                project.as_str().to_owned(),
                display_name(plan, project),
                &detail,
                cx,
            )
        }),
        cx,
    )
}

fn unresolved_section(plan: &ContentPlan, cx: &App) -> Option<AnyElement> {
    let mut seen = BTreeSet::new();
    section(
        "content-cart.unresolved-group",
        plan.unresolved().iter().filter_map(|item| {
            let key = match item.reason {
                UnresolvedReason::NoCompatibleVersion => "content-cart.no-compatible-version",
                UnresolvedReason::ProjectUnavailable => "content-cart.project-unavailable",
                UnresolvedReason::ManualOnly => "content-cart.manual-only",
                UnresolvedReason::Catalog => "content-cart.catalog-error",
            };
            let project = item.project.as_ref().map(ProjectRef::as_str);
            let version = item.version.as_ref().map(|version| version.as_str());
            if !seen.insert((key, project, version)) {
                return None;
            }
            let id =
                ElementId::from((ElementId::from(key), project.unwrap_or_default().to_owned()));
            let id = ElementId::from((id, version.unwrap_or_default().to_owned()));
            let name = item
                .project
                .as_ref()
                .map(|project| display_name(plan, project))
                .or(version)
                .unwrap_or_else(|| tr(cx, "content-cart.unknown"));
            Some(item_row(id, name, &unresolved_detail(item, key, cx), cx))
        }),
        cx,
    )
}

fn unresolved_detail(
    item: &axlauncher_core::desktop::content::Unresolved,
    key: &'static str,
    cx: &App,
) -> String {
    let reason = tr(cx, key);
    let Some(platform) = item.unavailable_fallback else {
        return reason.to_owned();
    };
    let source = crate::project_content::provider_label(platform.into());
    crate::i18n::interpolate(
        tr(cx, "content-cart.fallback-unavailable"),
        &[("reason", reason), ("source", source)],
    )
}

fn item_row(id: impl Into<ElementId>, name: &str, detail: &str, cx: &App) -> AnyElement {
    h_flex()
        .id(id)
        .gap_2()
        .min_w_0()
        .child(Label::new(name.to_owned()).text_sm())
        .child(
            Label::new(detail.to_owned())
                .text_sm()
                .text_color(cx.theme().muted_foreground),
        )
        .into_any_element()
}

#[cfg(test)]
#[path = "../../../../tests/frontend/app/src/content_cart/view.rs"]
mod tests;

fn download_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    if bytes < 1024 * 1024 {
        return format!("{:.1} KiB", bytes as f64 / 1024.0);
    }
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
}
