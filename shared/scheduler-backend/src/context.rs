use tokio::sync::watch;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Preparing,
    Cancelled,
    Finalizing,
}

/// Arbitrates cancellation and entry to finalization for one command.
#[derive(Clone)]
pub struct Cancellation(watch::Sender<Phase>);

impl Default for Cancellation {
    fn default() -> Self {
        Self(watch::Sender::new(Phase::Preparing))
    }
}

impl Cancellation {
    pub fn cancel(&self) {
        self.transition(Phase::Cancelled);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow() == Phase::Cancelled
    }

    pub fn cancelled(&self) -> impl Future<Output = ()> + Send + use<> {
        let mut state = self.0.subscribe();
        async move {
            drop(state.wait_for(|phase| *phase == Phase::Cancelled).await);
        }
    }

    pub(crate) fn begin_finalization(&self) -> bool {
        self.transition(Phase::Finalizing)
    }

    fn transition(&self, next: Phase) -> bool {
        self.0.send_if_modified(|phase| transition(phase, next))
    }
}

fn transition(phase: &mut Phase, next: Phase) -> bool {
    if *phase != Phase::Preparing {
        return false;
    }
    *phase = next;
    true
}

/// Supplies cooperative cancellation and a pipeline-owned progress callback.
pub struct CommandContext<P> {
    pub(crate) cancellation: Cancellation,
    pub(crate) progress: watch::Sender<Option<P>>,
}

impl<P> Clone for CommandContext<P> {
    fn clone(&self) -> Self {
        Self {
            cancellation: self.cancellation.clone(),
            progress: self.progress.clone(),
        }
    }
}

impl<P> CommandContext<P> {
    pub fn cancellation(&self) -> &Cancellation {
        &self.cancellation
    }

    pub fn report(&self, progress: P) {
        self.progress.send_replace(Some(progress));
    }
}
