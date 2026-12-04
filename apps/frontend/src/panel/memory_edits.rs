//! The active memory edit belongs to the current desktop view and data scope.

use std::rc::{Rc, Weak};
use std::sync::Arc;

use axlauncher_core::desktop::instance_settings::EditCancellation;
use axlauncher_ui::{AppContext, AsyncApp, Context, Task, WeakEntity};

pub(super) type MemoryCancel = Rc<dyn Fn()>;
pub(super) type MemorySave = (Task<Result<(), String>>, MemoryCancel);

#[derive(Clone, Default)]
pub(super) struct MemoryScope(Arc<()>);

impl MemoryScope {
    pub(super) fn matches(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Default)]
pub(super) struct MemoryEdits {
    scope: MemoryScope,
    active: Option<Weak<dyn Fn()>>,
}

impl MemoryEdits {
    pub(super) fn scope(&self) -> MemoryScope {
        self.scope.clone()
    }

    pub(super) fn begin(&mut self, cancel: &MemoryCancel) -> Weak<dyn Fn()> {
        self.cancel_active();
        let active = Rc::downgrade(cancel);
        self.active = Some(active.clone());
        active
    }

    pub(super) fn invalidate(&mut self) {
        self.cancel_active();
        self.scope = MemoryScope::default();
    }

    fn cancel_active(&mut self) {
        if let Some(active) = self.active.take().and_then(|active| active.upgrade()) {
            active();
        }
    }

    pub(super) fn accepts(&self, scope: &MemoryScope, active: &Weak<dyn Fn()>) -> bool {
        self.scope.matches(scope)
            && self
                .active
                .as_ref()
                .is_some_and(|current| current.ptr_eq(active))
    }
}

impl Drop for MemoryEdits {
    fn drop(&mut self) {
        self.cancel_active();
    }
}

impl super::RootView {
    pub(super) fn save_memory<T: Send + 'static>(
        &mut self,
        scope: MemoryScope,
        cx: &mut Context<'_, Self>,
        work: impl FnOnce(&EditCancellation) -> Result<T, String> + Send + 'static,
        apply: impl FnOnce(&mut Self, T, &mut Context<'_, Self>) -> Result<(), String> + 'static,
    ) -> MemorySave {
        let cancel = Arc::new(EditCancellation::default());
        let stop: MemoryCancel = Rc::new({
            let cancel = Arc::clone(&cancel);
            move || cancel.cancel()
        });
        let active = self.memory_edits.begin(&stop);
        let task = cx.background_spawn(async move { work(&cancel) });
        let save = cx.spawn(async move |view, cx| {
            let result = task.await?;
            Self::finish_memory_save(view, &scope, &active, result, apply, cx)
        });
        (save, stop)
    }

    fn finish_save<T>(
        &mut self,
        scope: &MemoryScope,
        active: &Weak<dyn Fn()>,
        result: T,
        apply: impl FnOnce(&mut Self, T, &mut Context<'_, Self>) -> Result<(), String>,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), String> {
        if !self.memory_edits.accepts(scope, active) {
            return Err("The settings location changed. Reopen the editor to continue.".into());
        }
        apply(self, result, cx)
    }

    fn finish_memory_save<T: Send + 'static>(
        view: WeakEntity<Self>,
        scope: &MemoryScope,
        active: &Weak<dyn Fn()>,
        result: T,
        apply: impl FnOnce(&mut Self, T, &mut Context<'_, Self>) -> Result<(), String> + 'static,
        cx: &mut AsyncApp,
    ) -> Result<(), String> {
        view.update(cx, |view, cx| {
            view.finish_save(scope, active, result, apply, cx)
        })
        .map_err(|error| error.to_string())?
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/frontend/src/panel/memory_edits.rs"]
mod tests;
