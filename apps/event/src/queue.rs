use std::collections::{HashMap, HashSet, VecDeque, hash_map::Entry};

use crate::contract::{EventId, EventMetadata, EventScope};
use crate::diagnostics::PublishRejection;
use crate::dispatch::Job;

#[derive(Default)]
pub(crate) struct Lane {
    active: Option<EventMetadata>,
    waiting: VecDeque<Job>,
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
            lanes: HashMap::new(),
            pending: HashSet::new(),
            recent: RecentIds::new(deduplication_window),
            active_scope_limit,
            scope_queue_limit,
        }
    }

    pub(crate) fn check(&self, metadata: EventMetadata) -> Result<(), PublishRejection> {
        self.check_id(metadata)?;
        match self.lanes.get(&metadata.scope) {
            Some(lane) if lane.waiting.len() == self.scope_queue_limit => {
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
        if self.pending.contains(&metadata.id) || self.recent.contains(metadata.id) {
            return Err(PublishRejection::Duplicate);
        }
        Ok(())
    }

    /// Enqueues an admitted job and reports whether its scope needs a runner.
    pub(crate) fn push(&mut self, job: Job) -> bool {
        let metadata = job.metadata();
        self.pending.insert(metadata.id);
        match self.lanes.entry(metadata.scope) {
            Entry::Occupied(mut entry) => {
                entry.get_mut().waiting.push_back(job);
                false
            }
            Entry::Vacant(entry) => {
                entry.insert(Lane {
                    active: None,
                    waiting: VecDeque::from([job]),
                });
                true
            }
        }
    }

    /// Claims the next job or retires its idle lane atomically with admission.
    pub(crate) fn next(&mut self, scope: EventScope) -> Option<Job> {
        let lane = self.lanes.get_mut(&scope).expect("running scope lane");
        let next = lane.waiting.pop_front();
        lane.active = next.as_ref().map(Job::metadata);
        if next.is_none() {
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

    /// Keeps the lane reserved until its interrupted receipts are dropped.
    pub(crate) fn interrupt(&mut self, scope: EventScope) -> Lane {
        self.close();
        let lane = std::mem::take(self.lanes.get_mut(&scope).expect("running scope lane"));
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
