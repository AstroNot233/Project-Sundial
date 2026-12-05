// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use axlauncher_core::desktop::content::ContentError;
use axlauncher_scheduler::UiKey;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{
    AnyElement, Context, Entity, IntoElement, Label, Select, SelectEvent, SelectItem, SelectState,
    SharedString, Window, v_flex,
};

use crate::{i18n::tr, ui_scheduler::submit_latest_window_reply};

use super::{Review, State};

const WORLDS: UiKey = "content-cart.worlds";

pub(super) type WorldPicker = Entity<SelectState<Vec<World>>>;

#[derive(Clone)]
pub(super) struct World(String);

impl SelectItem for World {
    type Value = String;

    fn title(&self) -> SharedString {
        self.0.clone().into()
    }

    fn value(&self) -> &String {
        &self.0
    }
}

impl Review {
    pub(super) fn load_worlds(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        self.world = None;
        self.worlds = None;
        self.plan = None;
        self.accepted.clear();
        let service = self.request.service.clone();
        let instance = self.request.instance.clone();
        self.await_worlds(
            async move { service.data_pack_worlds(&instance).await },
            window,
            cx,
        );
    }

    pub(super) fn await_worlds(
        &mut self,
        reply: impl Future<Output = Result<Vec<String>, ContentError>> + 'static,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.state = State::Loading;
        submit_latest_window_reply(&self.ui, WORLDS, reply, Self::apply_worlds, window, cx);
        cx.notify();
    }

    fn apply_worlds(
        &mut self,
        result: Result<Vec<String>, ContentError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let choices = match result {
            Ok(names) if !names.is_empty() => names,
            Ok(_) => {
                self.state = State::Failed("content-cart.no-worlds");
                return;
            }
            Err(error) => {
                tracing::debug!(%error, "could not read worlds for data pack review");
                self.state = State::Failed("content-cart.worlds-failed");
                return;
            }
        };
        let choices = choices.into_iter().map(World).collect();
        let picker = cx.new(|cx| SelectState::new(choices, None, window, cx));
        cx.subscribe_in(&picker, window, Self::choose_world)
            .detach();
        self.worlds = Some(picker);
        self.state = State::ChooseWorld;
    }

    fn choose_world(
        &mut self,
        _: &WorldPicker,
        event: &SelectEvent<Vec<World>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let SelectEvent::Confirm(Some(name)) = event else {
            return;
        };
        if self.world.as_ref() == Some(name) || self.state == State::Installing {
            return;
        }
        self.world = Some(name.clone());
        self.plan = None;
        self.accepted.clear();
        self.optional_page = 1;
        self.load(window, cx);
    }

    pub(super) fn world_picker(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let picker = self.worlds.as_ref()?;
        let label = tr(cx, "content-cart.world");
        Some(
            v_flex()
                .gap_1()
                .child(Label::new(label).text_sm())
                .child(
                    Select::new(picker)
                        .id("content-cart-world")
                        .accessibility_label(label)
                        .disabled(self.state == State::Installing),
                )
                .into_any_element(),
        )
    }
}
