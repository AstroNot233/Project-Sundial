use axlauncher_core::desktop::modpacks::ModpackInspectView;
use axlauncher_ui::{Context, Window};

use super::{ModpackImport, Preview, State, controls::inspect_path};
use crate::{file_picker::choose_file, i18n::tr, ui_scheduler::submit_window_reply};

impl ModpackImport {
    pub(super) fn choose_modpack(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !matches!(self.state, State::Idle) || !self.enabled {
            return;
        }
        self.state = State::Inspecting;
        self.error = None;
        self.root_data_packs = false;
        let selection = choose_file(tr(cx, "modpacks.choose-archive"), cx);
        let client = self.client.clone();
        let generation = self.generation;
        submit_window_reply(
            &self.ui,
            "modpack-inspect",
            async move { inspect_path(selection.await, &client).await },
            move |view, result, window, cx| {
                view.finish_modpack_preview(generation, result, window, cx);
            },
            window,
            cx,
        );
        cx.notify();
    }

    fn finish_modpack_preview(
        &mut self,
        generation: u64,
        result: Result<Option<ModpackInspectView>, String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if generation != self.generation || !matches!(self.state, State::Inspecting) {
            return;
        }
        let pack = match result {
            Ok(Some(pack)) => pack,
            other => {
                self.error = other.err();
                self.state = State::Idle;
                self.focus_modpack(window, cx);
                return;
            }
        };
        self.folder_name.update(cx, |input, cx| {
            input.set_value(pack.name().to_owned(), window, cx)
        });
        self.state = State::Preview(Preview::new(pack, cx));
        self.focus_modpack(window, cx);
    }
}
