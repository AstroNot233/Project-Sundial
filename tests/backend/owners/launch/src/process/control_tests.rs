// SPDX-FileCopyrightText: 2026 Axolotl Team
// SPDX-License-Identifier: GPL-3.0-only

use super::*;
use axlauncher_spi::game::{GameSignal, GameTermination};

fn record_spawn(sent: mpsc::Sender<u32>) -> Arc<GameObserver> {
    Arc::new(move |signal| {
        if let GameSignal::Spawned(pid) = signal {
            sent.send(pid).unwrap();
        }
    })
}

fn sleeping_command(directory: &std::path::Path) -> LaunchCommand {
    let mut command = exit_command(0, directory);
    #[cfg(windows)]
    let script = "ping -n 60 127.0.0.1 >NUL";
    #[cfg(unix)]
    let script = "sleep 60";
    command.args[1] = script.to_owned();
    command
}

#[test]
fn a_user_stop_finishes_with_a_stopped_terminal() {
    let directory = TempDir::new();
    let (sent, spawned) = mpsc::channel();
    let mut launch = GameLaunch::new(sleeping_command(directory.path()));
    launch.observer = record_spawn(sent);
    let stop = launch.stop.clone();
    let future = run(launch);
    spawned.recv_timeout(Duration::from_secs(5)).unwrap();
    let started = Instant::now();
    stop.store(true, std::sync::atomic::Ordering::Release);
    let run = block_on(future).unwrap();
    assert_eq!(run.termination, GameTermination::Stopped);
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[cfg(windows)]
#[test]
fn stopping_the_job_removes_its_grandchildren() {
    let directory = TempDir::new();
    let mut command = sleeping_command(directory.path());
    command.args[1] =
        "start /B cmd /C \"ping -n 60 127.0.0.1 >NUL\" & ping -n 60 127.0.0.1 >NUL".to_owned();
    let mut child = build(&command)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut tree = tree::Tree::new().unwrap();
    tree.attach(&child).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while tree.process_ids(&child).unwrap().len() < 3 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let descendants = tree.process_ids(&child).unwrap();
    tree.terminate(&mut child).unwrap();
    child.wait().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !tree.process_ids(&child).unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(descendants.len() >= 3);
    assert!(tree.process_ids(&child).unwrap().is_empty());
}

#[test]
fn inherited_console_pipes_have_a_bounded_drain() {
    let directory = TempDir::new();
    let mut command = sleeping_command(directory.path());
    #[cfg(windows)]
    let script = "start /B cmd /C \"ping -n 5 127.0.0.1 >NUL\" & exit 0";
    #[cfg(unix)]
    let script = "sleep 4 & exit 0";
    command.args[1] = script.to_owned();
    let started = Instant::now();
    block_on(run(GameLaunch::new(command))).unwrap();
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_stop_while_draining_an_exited_process_preserves_its_failure() {
    use axlauncher_spi::game::StartupFailure;

    let directory = TempDir::new();
    let mut command = sleeping_command(directory.path());
    #[cfg(windows)]
    let script = "echo Sound engine started & echo Created: 1024x1024 textures-atlas & start /B cmd /C \"ping -n 4 127.0.0.1 >NUL\" & exit 7";
    #[cfg(unix)]
    let script =
        "echo Sound engine started; echo Created: 1024x1024 textures-atlas; sleep 3 & exit 7";
    command.args[1] = script.to_owned();
    let (sent, spawned) = mpsc::channel();
    let mut launch = GameLaunch::new(command);
    launch.observer = record_spawn(sent);
    let stop = launch.stop.clone();
    let future = run(launch);
    spawned.recv_timeout(Duration::from_secs(5)).unwrap();
    std::thread::sleep(Duration::from_millis(750));
    stop.store(true, std::sync::atomic::Ordering::Release);
    let run = block_on(future).unwrap();
    assert_eq!(run.exit.code, Some(7));
    assert_eq!(
        run.termination,
        GameTermination::StartupFailed(StartupFailure::ExitedBeforeReady)
    );
    assert!(run.artifacts.is_some());
}
