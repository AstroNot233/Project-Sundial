// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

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
            .label(tr(
                cx,
                match self.state {
                    State::Installed | State::Installing => "content-cart.close",
                    _ => "content-index.cancel",
                },
            ))
            .on_click(|_, window, cx| window.close_dialog(cx));
        h_flex()
            .justify_end()
            .gap_2()
            .child(close)
            .when(self.state != State::Installed, |row| {
                row.child(self.primary_action(cx))
            })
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
            State::Installing => "content-cart.installing",
            State::Installed => "content-cart.installed",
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
                tr(cx, "content-cart.enable-group"),
                plan.enables()
                    .map(|(project, path)| project_row(plan, project, path, cx)),
            ))
            .children(section(
                tr(cx, "content-cart.satisfied-group"),
                plan.satisfied()
                    .map(|(project, path)| project_row(plan, project, path, cx)),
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
            .disabled(matches!(self.state, State::Installing | State::Installed))
            .on_click(cx.listener(move |view, checked, window, cx| {
                view.change_optional(project.clone(), *checked, window, cx)
            }))
    }
}

pub(super) fn optional_pages(plan: &ContentPlan) -> usize {
    plan.optional().len().div_ceil(OPTIONAL_PAGE_SIZE)
}

fn display_name<'a>(plan: &'a ContentPlan, project: &'a ProjectRef) -> &'a str {
    plan.project(project)
        .map_or_else(|| project.as_str(), |project| project.name())
}

fn section(title: &'static str, rows: impl Iterator<Item = AnyElement>) -> Option<AnyElement> {
    let mut rows = rows.peekable();
    rows.peek()?;
    Some(
        v_flex()
            .gap_1()
            .child(Label::new(title).text_sm())
            .children(rows)
            .into_any_element(),
    )
}

fn install_section(plan: &ContentPlan, cx: &App) -> Option<AnyElement> {
    section(
        tr(cx, "content-cart.install-group"),
        plan.installs().map(|(project, version, _)| {
            let detail = plan
                .notes()
                .iter()
                .filter(|note| &note.project == project)
                .map(|note| match note.kind {
                    PlanNoteKind::PreRelease => tr(cx, "content-cart.prerelease"),
                    PlanNoteKind::PinnedFallback => tr(cx, "content-cart.pinned-fallback"),
                });
            let detail = std::iter::once(version)
                .chain(detail)
                .collect::<Vec<_>>()
                .join(tr(cx, "discover.list-separator"));
            project_row(plan, project, &detail, cx)
        }),
    )
}

fn unresolved_section(plan: &ContentPlan, cx: &App) -> Option<AnyElement> {
    section(
        tr(cx, "content-cart.unresolved-group"),
        plan.unresolved().iter().map(|item| {
            let name = item
                .project
                .as_ref()
                .map(|project| display_name(plan, project))
                .or_else(|| item.version.as_ref().map(|version| version.as_str()))
                .unwrap_or_else(|| tr(cx, "content-cart.unknown"));
            let key = match item.reason {
                UnresolvedReason::NoCompatibleVersion => "content-cart.no-compatible-version",
                UnresolvedReason::ProjectUnavailable => "content-cart.project-unavailable",
                UnresolvedReason::ManualOnly => "content-cart.manual-only",
                UnresolvedReason::Catalog => "content-cart.catalog-error",
            };
            item_row(name, tr(cx, key), cx)
        }),
    )
}

fn project_row(plan: &ContentPlan, project: &ProjectRef, detail: &str, cx: &App) -> AnyElement {
    item_row(display_name(plan, project), detail, cx)
}

fn item_row(name: &str, detail: &str, cx: &App) -> AnyElement {
    h_flex()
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

fn download_size(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    if bytes < 1024 * 1024 {
        return format!("{:.1} KiB", bytes as f64 / 1024.0);
    }
    format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0))
}
