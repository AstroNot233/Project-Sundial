// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use axlauncher_network_spi::{ByteRange, DownloadBody, Network};
use futures::{Stream, StreamExt, stream::FuturesUnordered};
use tokio::{sync::watch, time::Instant};

use super::{
    RangeProgress, RangeSource,
    schedule::{Schedule, Work},
    segments::Segments,
};
use crate::retry::WaitBudget;
use crate::stage::Stage;
use crate::transfer::{Connection, CopyResult, SegmentActivity, Transfer, TransferError};
use crate::weighted::FileShare;

pub(super) struct RangePolicy {
    pub(super) parallelism: usize,
    pub(super) min_split: u64,
}

pub(super) async fn download<Net: Network, Body: DownloadBody>(
    transfer: &Transfer<'_, Net>,
    policy: RangePolicy,
    stage: &Stage,
    progress: &mut RangeProgress,
    initial: Option<(ByteRange, Connection<'_, Body>)>,
    wait: &mut WaitBudget,
) -> Result<(), TransferError> {
    let RangeProgress { source, work } = progress;
    let active = FuturesUnordered::new();
    let mut segments = Segments::new(policy.min_split);
    let (pause, paused) = watch::channel(None);
    if let Some((interval, connection)) = initial {
        active.push(run(
            transfer,
            stage,
            Work::fresh(interval),
            source,
            Some(connection),
            paused.clone(),
            segments.start(interval, true),
        ));
    }
    drive(
        (transfer, policy.parallelism),
        work,
        segments,
        active,
        pause,
        wait,
        |item, activity| {
            run(
                transfer,
                stage,
                item,
                source,
                None,
                paused.clone(),
                activity,
            )
        },
    )
    .await
}

async fn drive<F>(
    (transfer, parallelism): (&Transfer<'_, impl Network>, usize),
    work: &mut Schedule,
    mut segments: Segments,
    mut active: FuturesUnordered<F>,
    pause: watch::Sender<Option<u16>>,
    wait: &mut WaitBudget,
    start: impl Fn(Work, Arc<SegmentActivity>) -> F,
) -> Result<(), TransferError>
where
    F: Future<Output = (Work, CopyResult, Arc<SegmentActivity>)>,
{
    let share = transfer.share;
    let mut cooldown = None;
    let mut demand = parallelism;
    loop {
        let now = Instant::now();
        let allowed = share.map_or(parallelism, |share| share.target().max(1));
        if cooldown.is_none() {
            dispatch(work, &mut segments, &active, allowed, now, &start);
        }
        let hungry = cooldown.is_none() && active.len() >= allowed && segments.can_split(now);
        update_demand(
            share,
            &mut demand,
            if hungry { parallelism } else { active.len() },
        );
        if active.is_empty()
            && let Some(error) = cooldown
        {
            return Err(error);
        }
        if active.is_empty() && !work.wait_next(wait).await? {
            return Ok(());
        }
        if active.is_empty() {
            continue;
        }
        let delay = (cooldown.is_none() && active.len() < allowed)
            .then(|| work.next_delay())
            .flatten();
        let increase = share.filter(|_| hungry).map(|share| (share, active.len()));
        let Some((item, result, segment)) = next_event(&mut active, delay, increase, wait).await
        else {
            continue;
        };
        segments.finish(&segment);
        work.completed(transfer.attempts, item, result, &mut cooldown)?;
        if let Some(status) = cooldown.as_ref().and_then(TransferError::throttle_status) {
            pause.send_if_modified(|current| current.replace(status).is_none());
        }
        if let Some(share) = share {
            share.set_remaining(Some(work.unwritten() + segments.unwritten()));
        }
    }
}

fn dispatch<F>(
    work: &mut Schedule,
    segments: &mut Segments,
    active: &FuturesUnordered<F>,
    allowed: usize,
    now: Instant,
    start: impl Fn(Work, Arc<SegmentActivity>) -> F,
) {
    for _ in active.len()..allowed {
        let Some(item) = work.next().or_else(|| segments.split(now).map(Work::fresh)) else {
            break;
        };
        let activity = segments.start(item.interval(), false);
        active.push(start(item, activity));
    }
}

fn update_demand(share: Option<&FileShare<'_>>, demand: &mut usize, width: usize) {
    if let Some(share) = share
        && *demand != width
    {
        *demand = width;
        share.set_width(width);
    }
}

async fn next_event<T>(
    active: &mut (impl Stream<Item = T> + Unpin),
    delay: Option<Duration>,
    increase: Option<(&FileShare<'_>, usize)>,
    wait: &mut WaitBudget,
) -> Option<T> {
    let delay = delay.filter(|&delay| wait.allows(delay));
    let started = Instant::now();
    let result = tokio::select! {
        biased;
        completed = active.next() => completed,
        () = wait_retry(delay) => None,
        () = wait_increase(increase) => None,
    };
    if delay.is_some() {
        wait.charge(started);
    }
    result
}

async fn wait_retry(delay: Option<Duration>) {
    match delay {
        Some(delay) => tokio::time::sleep(delay).await,
        None => pending().await,
    }
}

async fn wait_increase(increase: Option<(&FileShare<'_>, usize)>) {
    match increase {
        Some((share, active)) => share.target_above(active).await,
        None => pending().await,
    }
}

async fn run<Net: Network>(
    transfer: &Transfer<'_, Net>,
    stage: &Stage,
    work: Work,
    source: &RangeSource,
    initial: Option<Connection<'_, impl DownloadBody>>,
    mut pause: watch::Receiver<Option<u16>>,
    activity: Arc<SegmentActivity>,
) -> (Work, CopyResult, Arc<SegmentActivity>) {
    let copying = transfer.segment(
        stage,
        source.total,
        source.validator.as_ref(),
        work.is_recovery(),
        &activity,
        initial,
    );
    let status = tokio::select! {
        biased;
        status = pause.wait_for(Option::is_some) => status.expect("active range schedule").expect("cooldown status"),
        result = copying => {
            let result = activity.finish(result);
            return (work, result, activity);
        }
    };
    stage.drain().await;
    let result = activity.finish(Err(TransferError::CoolingDown(status)));
    (work, result, activity)
}
