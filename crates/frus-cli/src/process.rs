// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! Ending a process together with every process it started (milestones 854 and 859).
//!
//! On Windows `taskkill /T` follows the tree. Elsewhere killing a child alone leaves what it
//! started running: cargo's compilers and build scripts, the hot-reload engine and its
//! application, `frus test`'s tests. The same commands are used on Linux and macOS, with only
//! what both read the same way:
//!
//! - `kill -s NAME -- PID…`: procps-ng (Linux) and the BSD `kill` of macOS both take a signal
//!   by name after `-s`, skip one `--` before the process ids, and read `-PID` after it as a
//!   process group. Without the `--`, procps-ng reads `-1234` as an option and signals nothing
//!   (milestone 843); macOS's would read it as a signal number.
//! - `pgrep -P PID`: both list the children of `PID`, one id a line, without a pattern (`-P` is
//!   a criterion of its own for each). macOS's leaves out `pgrep` itself and its ancestors,
//!   which are never in a tree this program started.

use std::process::{Child, Command, Stdio};

/// Ends `child` (whose id is `pid`) and the processes it started.
///
/// The tree is frozen from the top down (`SIGSTOP`, so that nothing in it starts anything more
/// while it is walked), then every process found is killed, and the process group `pid` leads
/// with them, when it leads one (see [`own_group`]): a process whose parent is already gone is
/// found there. A process that is not a group leader has no group of that number, and
/// signalling it does nothing.
pub(crate) fn kill_tree(child: &mut Child, pid: u32) {
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    #[cfg(unix)]
    {
        let mut tree = Vec::new();
        freeze_tree(pid, &mut tree);
        let mut targets: Vec<String> = tree.iter().map(u32::to_string).collect();
        targets.push(format!("-{pid}"));
        signal("KILL", &targets);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Sends `name` (`KILL`, `STOP`) to each of `targets`: process ids, or `-id` for a group.
#[cfg(unix)]
fn signal(name: &str, targets: &[String]) {
    let _ = Command::new("kill")
        .args(["-s", name, "--"])
        .args(targets)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Stops `pid` and, below it, every process it started, recording each one in `tree`.
#[cfg(unix)]
fn freeze_tree(pid: u32, tree: &mut Vec<u32>) {
    if tree.contains(&pid) {
        return;
    }
    signal("STOP", &[pid.to_string()]);
    tree.push(pid);
    for child in children(pid) {
        freeze_tree(child, tree);
    }
}

/// The processes whose parent is `pid`.
#[cfg(unix)]
fn children(pid: u32) -> Vec<u32> {
    Command::new("pgrep")
        .args(["-P", &pid.to_string()])
        .stderr(Stdio::null())
        .output()
        .map(|out| {
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .filter_map(|l| l.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Makes the process `command` starts lead a process group of its own, so that what it starts
/// can be ended with it ([`kill_tree`]), and a Ctrl+C meant for the agent's client does not
/// reach it. Nothing to do on Windows, where the tree is followed by `taskkill`.
pub(crate) fn own_group(command: &mut Command) -> &mut Command {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn alive(pid: u32) -> bool {
        // A process killed but not yet reaped by its parent is a zombie: gone for this purpose.
        let state = Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default();
        !state.is_empty() && !state.starts_with('Z')
    }

    /// **The whole tree goes**, on Linux and on macOS (CI runs this on both): a child, its
    /// grandchild, and a great-grandchild that leads a process group of its own, as the
    /// hot-reload engine does. Each writes its id to a file; none is left once the tree is
    /// killed.
    #[test]
    fn a_tree_is_ended_whole_with_a_group_leader_inside() {
        let dir = std::env::temp_dir().join(format!("frus-kill-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Each level a script of its own; the great-grandchild is made the leader of a group
        // of its own by perl's `setpgrp` (present on macOS and on CI's Linux), as `dx` is.
        let d = dir.display();
        let write = |name: &str, body: String| std::fs::write(dir.join(name), body).unwrap();
        write("c.sh", format!("echo $$ > {d}/c\nexec sleep 300\n"));
        write(
            "b.sh",
            format!("echo $$ > {d}/b\nperl -e 'setpgrp(0, 0); exec @ARGV' sh {d}/c.sh &\nwait\n"),
        );
        write("a.sh", format!("echo $$ > {d}/a\nsh {d}/b.sh &\nwait\n"));
        let mut command = Command::new("sh");
        command.arg(dir.join("a.sh"));
        let mut child = own_group(&mut command).spawn().unwrap();
        let pid = child.id();
        let deadline = Instant::now() + Duration::from_secs(20);
        let read = |name: &str| -> Option<u32> {
            std::fs::read_to_string(dir.join(name))
                .ok()
                .and_then(|t| t.trim().parse().ok())
        };
        while (read("a").is_none() || read("b").is_none() || read("c").is_none())
            && Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        let pids: Vec<u32> = ["a", "b", "c"]
            .iter()
            .map(|n| read(n).expect("every process said who it is"))
            .collect();
        assert!(pids.iter().all(|&p| alive(p)), "{pids:?}");
        let group = |pid: u32| {
            Command::new("ps")
                .args(["-o", "pgid=", "-p", &pid.to_string()])
                .output()
                .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
                .unwrap_or_default()
        };
        assert_eq!(group(pids[0]), pid.to_string(), "the child leads a group");
        assert_eq!(group(pids[2]), pids[2].to_string(), "and so does the last");
        kill_tree(&mut child, pid);
        let deadline = Instant::now() + Duration::from_secs(10);
        while pids.iter().any(|&p| alive(p)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let left: Vec<u32> = pids.iter().copied().filter(|&p| alive(p)).collect();
        assert!(left.is_empty(), "still running: {left:?} of {pids:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
