// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use std::task::{Context as TaskContext, Wake, Waker};

use super::*;

struct CountingWaker(Arc<AtomicUsize>);

impl Wake for CountingWaker {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

struct BlockingWaker {
    entered: std::sync::mpsc::Sender<()>,
    release: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
}

impl Wake for BlockingWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let _ = self.entered.send(());
        let _ = self.release.lock().unwrap().recv();
    }
}

type BlockedInbox = (
    tokio::sync::mpsc::Sender<()>,
    Arc<std::sync::Mutex<tokio::sync::mpsc::Receiver<()>>>,
    std::sync::mpsc::Receiver<()>,
    std::sync::mpsc::Sender<()>,
);

fn blocked_receiver() -> BlockedInbox {
    let (sender, mut receiver) = tokio::sync::mpsc::channel(1);
    let (entered, entered_rx) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    let waker = Waker::from(Arc::new(BlockingWaker {
        entered,
        release: std::sync::Mutex::new(release_rx),
    }));
    let mut task = TaskContext::from_waker(&waker);
    assert!(receiver.poll_recv(&mut task).is_pending());
    (
        sender,
        Arc::new(std::sync::Mutex::new(receiver)),
        entered_rx,
        release,
    )
}

fn deliver_blocked(gate: &DeliveryGate, sender: tokio::sync::mpsc::Sender<()>) {
    gate.deliver(|| {
        sender.try_send(()).unwrap();
    });
}

#[test]
fn closing_a_subscription_waits_for_an_in_flight_delivery() {
    let (sender, receiver, entered_rx, release) = blocked_receiver();
    let gate = Arc::new(DeliveryGate::default());
    let delivery = {
        let gate = Arc::clone(&gate);
        std::thread::spawn(move || deliver_blocked(&gate, sender))
    };
    entered_rx.recv_timeout(DEADLINE).unwrap();

    let (attempted, attempted_rx) = std::sync::mpsc::channel();
    let (closed, closed_rx) = std::sync::mpsc::channel();
    let close = {
        let gate = Arc::clone(&gate);
        let receiver = Arc::clone(&receiver);
        std::thread::spawn(move || {
            attempted.send(()).unwrap();
            close_inbox(&gate, &receiver);
            closed.send(()).unwrap();
        })
    };
    attempted_rx.recv_timeout(DEADLINE).unwrap();
    assert!(
        closed_rx.recv_timeout(Duration::from_millis(100)).is_err(),
        "closing must wait for an in-flight delivery to finish waking the task"
    );
    release.send(()).unwrap();
    closed_rx.recv_timeout(DEADLINE).unwrap();
    delivery.join().unwrap();
    close.join().unwrap();
}

#[test]
fn a_closed_subscription_does_not_deliver_again() {
    let gate = DeliveryGate::default();
    gate.close(|| {});
    let delivered = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&delivered);
    gate.deliver(move || {
        count.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(
        delivered.load(Ordering::SeqCst),
        0,
        "a closed subscription must not deliver again"
    );
}

#[test]
fn a_second_close_does_not_run_its_callback() {
    let gate = DeliveryGate::default();
    let closes = Arc::new(AtomicUsize::new(0));
    let first = Arc::clone(&closes);
    gate.close(move || {
        first.fetch_add(1, Ordering::SeqCst);
    });
    let second = Arc::clone(&closes);
    gate.close(move || {
        second.fetch_add(1, Ordering::SeqCst);
    });
    assert_eq!(
        closes.load(Ordering::SeqCst),
        1,
        "a second close, such as Drop after the quit hook, must not run again"
    );
}

#[test]
fn a_repeated_latest_close_does_not_send_again() {
    use std::future::Future;

    let (sender, mut receiver) = tokio::sync::watch::channel(false);
    let wakes = Arc::new(AtomicUsize::new(0));
    let waker = Waker::from(Arc::new(CountingWaker(Arc::clone(&wakes))));
    let mut task = TaskContext::from_waker(&waker);

    let mut changed = Box::pin(receiver.changed());
    assert!(changed.as_mut().poll(&mut task).is_pending());

    let gate = DeliveryGate::default();
    close_latest(&gate, &sender);
    assert!(changed.as_mut().poll(&mut task).is_ready());
    let first_wakes = wakes.load(Ordering::SeqCst);
    drop(changed);

    let mut changed = Box::pin(receiver.changed());
    assert!(changed.as_mut().poll(&mut task).is_pending());
    close_latest(&gate, &sender);
    assert!(changed.as_mut().poll(&mut task).is_pending());
    assert_eq!(
        wakes.load(Ordering::SeqCst),
        first_wakes,
        "a second latest close must not wake the projection task again"
    );
}
