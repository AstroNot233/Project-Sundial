// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::{cell::Cell, collections::BTreeSet};

use axlauncher_core::desktop::{
    bootstrap::modpack_client, content_catalog::Provider, events::DesktopLifecycle,
    instance_model::InstanceRoot, settings::LauncherLanguage,
};
use axlauncher_storage::DataDir;
use axlauncher_ui::{
    ElementId, IntoElement, Palette, Render, WindowOptions, accessibility_snapshots, kit,
};
use gpui::{TestAppContext, VisualTestContext};

use super::*;

struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        v_flex()
    }
}

#[test]
fn a_catalog_install_opens_with_editable_folder_and_destination_before_download() {
    let fixture = Fixture::new();
    let mut window = VisualTestContext::from_window(fixture.window, &fixture.app);
    let form = window.update(|window, cx| fixture.show(window, cx));
    window.run_until_parked();
    window.update(|window, cx| {
        assert_eq!(form.read(cx).folder(cx).unwrap(), "Test Pack (2)");
        assert!(form.read(cx).destination.selected(cx).is_none());
        assert!(fixture.events.download_center().snapshot().1.is_empty());
        assert_eq!(fixture.submissions.get(), 0);
        window.draw(cx).clear(cx);
        let controls = accessibility_snapshots(window);
        let confirm = ElementId::from("modpack-install-confirm");
        assert!(
            controls
                .iter()
                .any(|item| item.path().contains(&confirm) && item.disabled() == Some(true))
        );
        let cancel = ElementId::from("modpack-install-cancel");
        assert!(controls.iter().any(|item| item.path().contains(&cancel)));
        let version = ElementId::from("modpack-install-version");
        assert!(controls.iter().any(|item| item.path().contains(&version)));
        let destination = ElementId::from("modpack-install-destination");
        assert!(
            controls
                .iter()
                .any(|item| item.path().contains(&destination))
        );
    });
    fixture.app.quit();
}

#[test]
fn cancelling_the_install_dialog_does_not_submit_a_request() {
    let fixture = Fixture::new();
    let mut window = VisualTestContext::from_window(fixture.window, &fixture.app);
    window.update(|window, cx| {
        fixture.show(window, cx);
    });
    window.run_until_parked();
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert_eq!(fixture.submissions.get(), 0);
    assert!(fixture.events.download_center().snapshot().1.is_empty());
    fixture.app.quit();
}

#[test]
fn switching_catalog_source_restores_each_version_picker() {
    let fixture = Fixture::new();
    let mut window = VisualTestContext::from_window(fixture.window, &fixture.app);
    window.update(|window, cx| {
        let form = fixture.show(window, cx);
        form.update(cx, |form, cx| assert_restored_pickers(form, window, cx));
    });
    fixture.app.quit();
}

fn assert_restored_pickers(
    form: &mut CatalogForm,
    window: &mut Window,
    cx: &mut Context<'_, CatalogForm>,
) {
    form.project.alternatives = Some((Provider::CurseForge, "42".into()));
    let modern = form.versions.clone();
    let alternate = CatalogProject {
        provider: Provider::CurseForge,
        project_id: "42".into(),
        name: form.project.name.clone(),
        preferred: None,
        alternatives: None,
    };
    let alternate = modern.read(cx).for_project(&alternate);
    let forge = cx.new(|_| alternate);
    form.alternative_versions = Some(forge.clone());
    form.select_source(&1, window, cx);
    assert_eq!(form.project.provider, Provider::CurseForge);
    assert_eq!(form.project.project_id, "42");
    assert_eq!(form.versions.entity_id(), forge.entity_id());
    form.select_source(&0, window, cx);
    assert_eq!(form.project.provider, Provider::Modrinth);
    assert_eq!(form.project.project_id, "fixture");
    assert_eq!(form.versions.entity_id(), modern.entity_id());
}

struct Fixture {
    app: TestAppContext,
    window: axlauncher_ui::AnyWindowHandle,
    _lifecycle: DesktopLifecycle,
    events: DesktopEvents,
    paths: DataRoot,
    _scratch: tempfile::TempDir,
    submissions: Rc<Cell<usize>>,
}

impl Fixture {
    fn new() -> Self {
        let lifecycle = DesktopLifecycle::start().unwrap();
        let events = lifecycle.events();
        let scratch = tempfile::tempdir().unwrap();
        let paths = DataDir::isolated(scratch.path()).unwrap().into();
        let app = TestAppContext::single();
        let window = app.update(|cx| {
            kit::init(cx);
            Palette::Dark.install(cx);
            crate::i18n::set_language(LauncherLanguage::English, cx);
            kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Empty))
                .unwrap()
                .0
        });
        Self {
            app,
            window,
            _lifecycle: lifecycle,
            events,
            paths,
            _scratch: scratch,
            submissions: Rc::new(Cell::new(0)),
        }
    }

    fn show(&self, window: &mut Window, cx: &mut App) -> Entity<CatalogForm> {
        let project = CatalogProject {
            alternatives: None,
            provider: Provider::Modrinth,
            project_id: "fixture".into(),
            name: "Test Pack".into(),
            preferred: None,
        };
        let location = InstallLocation {
            roots: Vec::new(),
            folders: vec![(
                InstanceRoot::Workspace,
                BTreeSet::from(["test pack".into()]),
            )],
        };
        let attempts = cx.new(|_| ModpackAttempts::new(modpack_client(&self.events)));
        let form = cx.new(|cx| {
            CatalogForm::new(
                project,
                (self.paths.clone(), self.events.clone()),
                location,
                attempts,
                window,
                cx,
            )
        });
        let submissions = self.submissions.clone();
        show_form(
            form.clone(),
            Rc::new(move |_, _, _| {
                submissions.set(submissions.get() + 1);
                Ok(())
            }),
            window,
            cx,
        );
        form
    }
}
