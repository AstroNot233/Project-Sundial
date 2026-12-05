use std::any::TypeId;
use std::cmp::Reverse;
use std::sync::{Arc, Mutex, Weak};

use crate::contract::{EventId, EventScope};
use crate::diagnostics::CallbackStage;
use crate::registration::{Registration, RegistrationKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RegistrationError {
    #[error("callback id must be a nonempty source-level label")]
    EmptyId,
    #[error("callback {0} must have a nonzero timeout")]
    ZeroTimeout(&'static str),
    #[error("overlapping registrations for {stage:?} callback {id}")]
    Duplicate {
        id: &'static str,
        stage: CallbackStage,
    },
}

/// Removes a runtime registration from future dispatch snapshots when dropped.
#[must_use = "keep the guard alive for as long as the callback is registered"]
pub struct ScopedRegistration {
    registry: Weak<Mutex<Registry>>,
    scope: EventScope,
    event: Option<EventId>,
    key: RegistrationKey,
}

impl Drop for ScopedRegistration {
    fn drop(&mut self) {
        if let Some(registry) = self.registry.upgrade() {
            let removed = registry
                .lock()
                .expect("registry mutex")
                .remove(self.scope, self.event, self.key);
            drop(removed);
        }
    }
}

struct ScopedCallback {
    scope: EventScope,
    event: Option<EventId>,
    registration: Arc<Registration>,
}

#[derive(Default)]
pub(crate) struct Registry {
    callbacks: Vec<ScopedCallback>,
}

impl Registry {
    pub(crate) fn register(
        registry: &Arc<Mutex<Self>>,
        scope: EventScope,
        event: Option<EventId>,
        registration: Registration,
    ) -> Result<ScopedRegistration, RegistrationError> {
        let registration = Arc::new(registration);
        registry
            .lock()
            .expect("registry mutex")
            .insert(scope, event, &registration)?;
        Ok(ScopedRegistration {
            registry: Arc::downgrade(registry),
            scope,
            event,
            key: registration.key(),
        })
    }

    fn insert(
        &mut self,
        scope: EventScope,
        event: Option<EventId>,
        registration: &Arc<Registration>,
    ) -> Result<(), RegistrationError> {
        let key = registration.key();
        let options = registration.options();
        if key.id.trim().is_empty() {
            return Err(RegistrationError::EmptyId);
        }
        if options.timeout.is_zero() {
            return Err(RegistrationError::ZeroTimeout(key.id));
        }
        if self.callbacks.iter().any(|item| {
            item.registration.key() == key
                && item.scope == scope
                && (item.event.is_none() || event.is_none() || item.event == event)
        }) {
            return Err(RegistrationError::Duplicate {
                id: key.id,
                stage: key.stage,
            });
        }
        self.callbacks.push(ScopedCallback {
            scope,
            event,
            registration: Arc::clone(registration),
        });
        self.callbacks.sort_by_key(|item| {
            (
                item.registration.key().stage,
                Reverse(item.registration.options().priority),
            )
        });
        Ok(())
    }

    fn remove(
        &mut self,
        scope: EventScope,
        event: Option<EventId>,
        key: RegistrationKey,
    ) -> Option<ScopedCallback> {
        self.callbacks
            .iter()
            .position(|item| {
                item.scope == scope && item.event == event && item.registration.key() == key
            })
            .map(|index| self.callbacks.remove(index))
    }

    pub(crate) fn matching(
        &self,
        event: TypeId,
        scope: EventScope,
        id: EventId,
    ) -> Vec<Arc<Registration>> {
        self.callbacks
            .iter()
            .filter(|item| {
                item.registration.key().event == event
                    && item.scope == scope
                    && item.event.is_none_or(|reserved| reserved == id)
            })
            .map(|item| Arc::clone(&item.registration))
            .collect()
    }
}
