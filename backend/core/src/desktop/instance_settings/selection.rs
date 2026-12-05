use std::num::NonZeroU16;

use axlauncher_event::{
    EventCategory, EventEnvelope, EventOrigin, EventPayload, LifecyclePhase, Reservation,
    ReserveError,
};

use super::{
    data::DataRoot,
    events::{DesktopEvents, publish_reserved},
    instance_model::{InstanceId, InstanceRoot},
};

/// The selected profile in the current desktop session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceSessionApplied(Option<InstanceId>);

impl InstanceSessionApplied {
    pub const fn selected(self) -> Option<InstanceId> {
        self.0
    }
}

impl EventPayload for InstanceSessionApplied {
    const CATEGORY: EventCategory = EventCategory::Instance;
    const PHASE: LifecyclePhase = LifecyclePhase::Observed;
    const SCHEMA_VERSION: NonZeroU16 = crate::desktop::EVENT_SCHEMA_VERSION;
}

/// A session selection whose observation can be published after the view applies it.
pub struct InstanceSelection {
    slot: Reservation,
    event: EventEnvelope<InstanceSessionApplied>,
}

impl InstanceSelection {
    pub fn applied(self) {
        publish_reserved(self.slot, self.event);
    }
}

/// Capacity set aside before a profile commit that may change the view's selection.
pub struct InstanceSelectionSlot(Reservation);

impl InstanceSelectionSlot {
    pub(super) fn from_reservation(slot: Reservation) -> Self {
        Self(slot)
    }

    pub fn applied(
        self,
        previous: Option<InstanceId>,
        selected: Option<InstanceId>,
        origin: EventOrigin,
    ) -> bool {
        if previous == selected {
            return false;
        }
        let event = self
            .0
            .envelope(origin, InstanceSessionApplied(selected), None);
        publish_reserved(self.0, event);
        true
    }
}

impl InstanceRoot {
    /// Capacity for one selection observation on the selected instance's root.
    pub fn prepare_selection(
        &self,
        data: &DataRoot,
        events: &DesktopEvents,
        previous: Option<InstanceId>,
        selected: Option<InstanceId>,
        origin: EventOrigin,
    ) -> Result<Option<InstanceSelection>, ReserveError> {
        if previous == selected {
            return Ok(None);
        }
        let slot = events.try_reserve(self.scope(data, events))?;
        let event = slot.envelope(origin, InstanceSessionApplied(selected), None);
        Ok(Some(InstanceSelection { slot, event }))
    }
}
