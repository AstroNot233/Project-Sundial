// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

//! Library rows and the tools shown under the selected instance.

use axlauncher_core::desktop::instance_model::Instance;
use axlauncher_ui::prelude::*;
use axlauncher_ui::{Context, IntoElement, h_flex, v_flex};

use super::{RootView, instance_row};
use crate::panel::java::InstancePicker;

impl RootView {
    pub(super) fn render_instance(
        &self,
        index: usize,
        entry: &Instance,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        let directory = entry.location().directory();
        let selected = self.instances.is_selected(directory);
        let row = instance_row::row(
            entry,
            instance_row::RowState {
                index,
                selected,
                installations: self.installations.get(entry.location().game_root()),
                launch: self.launches.get(directory),
                availability: instance_row::Availability {
                    changing_folder: self.instance_folder_is_busy(directory),
                    launch_pending: self.account_selection_pending(cx)
                        || self.java_write_pending(entry, cx),
                },
            },
            cx,
            Self::row_listener(entry.location().directory().to_path_buf(), cx),
        );
        v_flex().child(row).when(selected, |instance| {
            instance.child(self.render_instance_tools(entry, cx))
        })
    }

    fn render_instance_tools(
        &self,
        entry: &Instance,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        v_flex()
            .gap_2()
            .px_7()
            .py_3()
            .child(InstancePicker::new(self.java.clone(), entry))
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .children(self.instance_memory_button(entry, cx))
                    .children(self.instance_upgrade_button(entry, cx))
                    .children(self.instance_isolation_button(entry, cx))
                    .children(self.rename_instance_button(entry, cx))
                    .children(self.instance_folder_buttons(entry, cx)),
            )
    }
}
