use std::collections::{HashMap, HashSet, VecDeque};

use crate::contract::{EventId, EventMetadata, EventScope};
use crate::diagnostics::{PublishRejection, QueueStats};
use crate::dispatch::Job;

#[derive(Default)]
pub(crate) struct Lane {
    active: Option<EventMetadata>,
    waiting: VecDeque<Job>,
    reserved: usize,
    running: bool,
}

impl Lane {
    pub(crate) fn events(&self) -> impl Iterator<Item = EventMetadata> {
        self.active
            .iter()
            .copied()
            .chain(self.waiting.iter().map(Job::metadata))
    }
}

pub(crate) struct Queue {
    closed: bool,
    interrupted: bool,
    lanes: HashMap<EventScope, Lane>,
    pending: HashSet<EventId>,
    recent: RecentIds,
    active_scope_limit: usize,
    scope_queue_limit: usize,
}

impl Queue {
    pub(crate) fn new(
        active_scope_limit: usize,
        scope_queue_limit: usize,
        deduplication_window: usize,
    ) -> Self {
        Self {
            closed: false,
            interrupted: false,
            lanes: HashMap::new(),
            pending: HashSet::new(),
            recent: RecentIds::new(deduplication_window),
            active_scope_limit,
            scope_queue_limit,
        }
    }

    pub(crate) fn check(&self, metadata: EventMetadata) -> Result<(), PublishRejection> {
        self.check_id(metadata)?;
        self.check_capacity(metadata.scope, 1)
    }

    fn check_capacity(&self, scope: EventScope, count: usize) -> Result<(), PublishRejection> {
        if count > self.scope_queue_limit {
            return Err(PublishRejection::ScopeFull);
        }
        match self.lanes.get(&scope) {
            Some(lane) if lane.waiting.len() + lane.reserved > self.scope_queue_limit - count => {
                Err(PublishRejection::ScopeFull)
            }
            None if self.lanes.len() == self.active_scope_limit => {
                Err(PublishRejection::ActiveScopesFull)
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn check_id(&self, metadata: EventMetadata) -> Result<(), PublishRejection> {
        if self.closed {
            return Err(PublishRejection::Closed);
        }
        self.check_duplicate(metadata)
    }

    fn check_duplicate(&self, metadata: EventMetadata) -> Result<(), PublishRejection> {
        if self.pending.contains(&metadata.id) || self.recent.contains(metadata.id) {
            return Err(PublishRejection::Duplicate);
        }
        Ok(())
    }

    pub(crate) fn reserve(
        &mut self,
        scope: EventScope,
        count: usize,
    ) -> Result<(), PublishRejection> {
        if self.closed {
            return Err(PublishRejection::Closed);
        }
        self.check_capacity(scope, count)?;
        self.lanes.entry(scope).or_default().reserved += count;
        Ok(())
    }

    pub(crate) fn release(&mut self, scope: EventScope) {
        let lane = self.lanes.get_mut(&scope).expect("reserved scope");
        lane.reserved -= 1;
        if lane.reserved == 0 && !lane.running {
            self.lanes.remove(&scope);
        }
    }

    pub(crate) fn check_reserved(
        &self,
        scope: EventScope,
        metadata: EventMetadata,
    ) -> Result<(), PublishRejection> {
        if metadata.scope != scope {
            return Err(PublishRejection::ReservationScope);
        }
        if self.interrupted {
            return Err(PublishRejection::Closed);
        }
        self.check_duplicate(metadata)
    }

    /// Enqueues an admitted job and reports whether its scope needs a runner.
    pub(crate) fn push(&mut self, job: Job) -> bool {
        let metadata = job.metadata();
        self.pending.insert(metadata.id);
        let lane = self.lanes.entry(metadata.scope).or_default();
        lane.waiting.push_back(job);
        !std::mem::replace(&mut lane.running, true)
    }

    /// Claims the next job or retires its idle lane atomically with admission.
    pub(crate) fn next(&mut self, scope: EventScope) -> Option<Job> {
        let lane = self.lanes.get_mut(&scope).expect("running scope lane");
        let next = lane.waiting.pop_front();
        lane.active = next.as_ref().map(Job::metadata);
        lane.running = next.is_some();
        if !lane.running && lane.reserved == 0 {
            self.lanes.remove(&scope);
        }
        next
    }

    pub(crate) fn complete(&mut self, metadata: EventMetadata) {
        self.lanes
            .get_mut(&metadata.scope)
            .expect("running scope lane")
            .active = None;
        self.pending.remove(&metadata.id);
        self.recent.insert(metadata.id);
    }

    pub(crate) fn close(&mut self) {
        self.closed = true;
    }

    pub(crate) fn drained(&self) -> bool {
        self.closed && self.lanes.is_empty()
    }

    pub(crate) fn stats(&self) -> QueueStats {
        QueueStats {
            queued: self.pending.len(),
            active_scopes: self.lanes.len(),
        }
    }

    /// Keeps the lane reserved until its interrupted receipts are dropped.
    pub(crate) fn interrupt(&mut self, scope: EventScope) -> Lane {
        self.close();
        self.interrupted = true;
        let current = self.lanes.get_mut(&scope).expect("running scope lane");
        let lane = Lane {
            active: current.active.take(),
            waiting: std::mem::take(&mut current.waiting),
            ..Lane::default()
        };
        for event in lane.events() {
            self.pending.remove(&event.id);
        }
        lane
    }
}

struct RecentIds {
    members: HashSet<EventId>,
    order: VecDeque<EventId>,
    limit: usize,
}

impl RecentIds {
    fn new(limit: usize) -> Self {
        Self {
            members: HashSet::new(),
            order: VecDeque::new(),
            limit,
        }
    }

    fn contains(&self, id: EventId) -> bool {
        self.members.contains(&id)
    }

    fn insert(&mut self, id: EventId) {
        if self.order.len() == self.limit {
            let evicted = self.order.pop_front().expect("full deduplication window");
            self.members.remove(&evicted);
        }
        self.order.push_back(id);
        self.members.insert(id);
    }
}
