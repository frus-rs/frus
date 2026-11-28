// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus mcp` spoken to the way an agent's client speaks to it: the program started, JSON-RPC
//! written to its standard input and read from its standard output, a message a line
//! (milestone 854). A request that waits does not hold the others up, and a request the client
//! cancels stops and is not answered. Since milestone 859: resources, prompts, progress, and a
//! cancelled reload that abandons its rebuild.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A `frus mcp` started in `dir`, its answers read on a thread.
struct Mcp {
    child: Child,
    input: Option<ChildStdin>,
    answers: Receiver<String>,
    /// Answers read while another was waited for.
    early: Vec<String>,
}

impl Mcp {
    fn start(dir: &Path, envs: &[(&str, &Path)]) -> Mcp {
        let mut command = Command::new(env!("CARGO_BIN_EXE_frus"));
        command
            .arg("mcp")
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        for (key, value) in envs {
            command.env(key, value);
        }
        let mut child = command.spawn().expect("frus mcp starts");
        let out = child.stdout.take().unwrap();
        let (send, answers) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if send.send(line).is_err() {
                    break;
                }
            }
        });
        let input = child.stdin.take();
        let mut mcp = Mcp {
            child,
            input,
            answers,
            early: Vec::new(),
        };
        mcp.send(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#);
        mcp.answer(1, Duration::from_secs(20));
        mcp.send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        mcp
    }

    fn send(&mut self, line: &str) {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{line}").unwrap();
        input.flush().unwrap();
    }

    /// A tool's call, as request `id`.
    fn call(&mut self, id: u32, tool: &str, arguments: &str) {
        self.send(&format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"{tool}","arguments":{arguments}}}}}"#
        ));
    }

    /// A tool's call, as request `id`, asking to hear its progress under `token`.
    fn call_with_progress(&mut self, id: u32, tool: &str, arguments: &str, token: &str) {
        self.send(&format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"{tool}","arguments":{arguments},"_meta":{{"progressToken":"{token}"}}}}}}"#
        ));
    }

    /// A request other than a tool's call, as `id`.
    fn request(&mut self, id: u32, method: &str, params: &str) {
        self.send(&format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#
        ));
    }

    /// The progress notifications read so far for `token`, in order (taken out of the lines
    /// kept), after reading whatever has arrived.
    fn progress(&mut self, token: &str) -> Vec<String> {
        while let Ok(line) = self.answers.try_recv() {
            self.early.push(line);
        }
        let mark = format!(r#""progressToken":"{token}""#);
        let (mine, others): (Vec<String>, Vec<String>) = self
            .early
            .drain(..)
            .partition(|l| l.contains("notifications/progress") && l.contains(&mark));
        self.early = others;
        mine
    }

    fn cancel(&mut self, id: u32) {
        self.send(&format!(
            r#"{{"jsonrpc":"2.0","method":"notifications/cancelled","params":{{"requestId":{id},"reason":"the user stopped it"}}}}"#
        ));
    }

    /// The answer to request `id`, waited for up to `wait`; answers to others are kept.
    fn answer(&mut self, id: u32, wait: Duration) -> String {
        self.try_answer(id, wait)
            .unwrap_or_else(|| panic!("no answer to {id} in {wait:?}; others: {:?}", self.early))
    }

    fn try_answer(&mut self, id: u32, wait: Duration) -> Option<String> {
        if let Some(at) = self.early.iter().position(|a| id_of(a) == Some(id)) {
            return Some(self.early.remove(at));
        }
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.answers.recv_timeout(left) {
                Ok(line) if id_of(&line) == Some(id) => return Some(line),
                Ok(line) => self.early.push(line),
                Err(RecvTimeoutError::Timeout) => return None,
                Err(RecvTimeoutError::Disconnected) => panic!("frus mcp ended"),
            }
        }
    }

    /// Closes standard input, as a client that is done does, and waits for the server to end.
    fn finish(mut self) -> bool {
        drop(self.input.take());
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            if let Ok(Some(status)) = self.child.try_wait() {
                return status.success();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
        false
    }
}

impl Drop for Mcp {
    /// A test that failed half way still lets the server stop the runs it launched: its input
    /// is closed first, and it is killed only if it does not end.
    fn drop(&mut self) {
        drop(self.input.take());
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.kill();
    }
}

/// The id of an answer: the first `"id":` of the line, which is the message's own (the texts
/// inside have their quotes escaped).
fn id_of(line: &str) -> Option<u32> {
    let rest = &line[line.find("\"id\":")? + 5..];
    let end = rest.find([',', '}']).unwrap_or(rest.len());
    rest[..end].trim().parse::<f64>().ok().map(|n| n as u32)
}

/// What a fake application's DevTools saw.
#[derive(Default)]
struct Seen {
    /// A `tree` call arrived (and is held, unanswered).
    tree_asked: AtomicBool,
    /// The connection of the held `tree` call was closed by the server.
    tree_dropped: AtomicBool,
}

/// A fake application's DevTools: `status` and `hello` answered at once, each connection on a
/// thread of its own; `tree` held, unanswered, until the caller hangs up.
fn fake_devtools(seen: Arc<Seen>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let seen = seen.clone();
            std::thread::spawn(move || answer_devtools(stream, &seen));
        }
    });
    format!("http://127.0.0.1:{port}/?token=t0k3n")
}

fn answer_devtools(mut stream: TcpStream, seen: &Seen) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut length = 0;
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap_or(0) > 0 {
        if line.trim().is_empty() {
            break;
        }
        if let Some(n) = line.strip_prefix("Content-Length: ") {
            length = n.trim().parse().unwrap();
        }
        line.clear();
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let body = String::from_utf8_lossy(&body);
    let result = if body.contains(r#""method":"status""#) {
        r#"{"app":"counter","device":"Windows"}"#
    } else if body.contains(r#""method":"hello""#) {
        r#"{"platform":"windows","size":{"width":400,"height":300},"devicePixelRatio":1}"#
    } else if body.contains(r#""method":"tree""#) {
        seen.tree_asked.store(true, Ordering::SeqCst);
        // Held: the answer never comes. The server hanging up ends the read.
        let mut rest = [0u8; 64];
        loop {
            match stream.read(&mut rest) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
        seen.tree_dropped.store(true, Ordering::SeqCst);
        return;
    } else {
        r#"{}"#
    };
    let body = format!(r#"{{"result":{result}}}"#);
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

fn wait_for(what: &AtomicBool, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    while Instant::now() < deadline {
        if what.load(Ordering::SeqCst) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// A directory of its own under the system's temporary one.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("frus-mcp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// **While a call waits on the application, the others are answered**, and a cancelled call
/// hangs up on the application and is never answered.
#[test]
fn a_call_that_waits_holds_nothing_up_and_a_cancelled_one_stops() {
    let seen = Arc::new(Seen::default());
    let uri = fake_devtools(seen.clone());
    let dir = scratch("waits");
    let mut mcp = Mcp::start(&dir, &[]);

    mcp.call(2, "attach_app", &format!(r#"{{"uri":"{uri}"}}"#));
    let attached = mcp.answer(2, Duration::from_secs(20));
    assert!(attached.contains("Attached to counter@"), "{attached}");

    // The tree is asked for, and the application does not answer.
    mcp.call(3, "get_widget_tree", "{}");
    assert!(wait_for(&seen.tree_asked, Duration::from_secs(20)));

    // Meanwhile: a status, which itself asks the application, and a ping.
    mcp.call(4, "app_status", "{}");
    mcp.send(r#"{"jsonrpc":"2.0","id":5,"method":"ping"}"#);
    let status = mcp.answer(4, Duration::from_secs(20));
    assert!(status.contains("is running on Windows"), "{status}");
    mcp.answer(5, Duration::from_secs(10));
    assert!(
        mcp.try_answer(3, Duration::ZERO).is_none(),
        "the tree is still waited for"
    );

    // Cancelled: the server stops waiting and hangs up on the application.
    mcp.cancel(3);
    assert!(
        wait_for(&seen.tree_dropped, Duration::from_secs(10)),
        "the cancelled call stopped waiting for the application"
    );
    // And it is never answered: a ping sent after it comes back, and still nothing for 3.
    mcp.send(r#"{"jsonrpc":"2.0","id":6,"method":"ping"}"#);
    mcp.answer(6, Duration::from_secs(10));
    assert_eq!(mcp.try_answer(3, Duration::from_secs(2)), None);

    assert!(mcp.finish(), "frus mcp ends cleanly when its input closes");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Whether the process `pid` is still running.
fn alive(pid: u32) -> bool {
    if cfg!(windows) {
        let out = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&pid.to_string())
    } else {
        Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}

/// **`app_status` answers while `launch_app` waits for the build**, and cancelling the launch
/// ends the run it started, its build with it.
///
/// The application's build script writes its process id and sleeps: the build lasts as long as
/// the test needs it to.
#[test]
fn app_status_answers_while_launch_app_builds_and_a_cancelled_launch_ends_its_build() {
    let dir = scratch("launch");
    let app = dir.join("slowapp");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(
        app.join("Cargo.toml"),
        "[package]\nname = \"slowapp\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(app.join("src/main.rs"), "fn main() {}\n").unwrap();
    std::fs::write(
        app.join("build.rs"),
        "fn main() {\n    let dir = std::env::var(\"CARGO_MANIFEST_DIR\").unwrap();\n    \
         std::fs::write(format!(\"{dir}/build.pid\"), std::process::id().to_string()).unwrap();\n    \
         std::thread::sleep(std::time::Duration::from_secs(300));\n}\n",
    )
    .unwrap();
    let target = dir.join("target");
    let mut mcp = Mcp::start(&app, &[("CARGO_TARGET_DIR", &target)]);
    let device = this_computer();
    mcp.call(
        2,
        "launch_app",
        &format!(r#"{{"device":"{device}","flags":["--no-hot"],"wait_seconds":600}}"#),
    );

    // The build is under way: its script has said who it is.
    let pid_file = app.join("build.pid");
    let deadline = Instant::now() + Duration::from_secs(300);
    while !pid_file.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    let pid: u32 = std::fs::read_to_string(&pid_file)
        .expect("the build script ran")
        .trim()
        .parse()
        .unwrap();
    assert!(alive(pid));

    // While launch_app waits, app_status answers, and sees the run building.
    let asked = Instant::now();
    mcp.call(3, "app_status", "{}");
    let status = mcp.answer(3, Duration::from_secs(20));
    assert!(asked.elapsed() < Duration::from_secs(10));
    assert!(status.contains("building or starting"), "{status}");
    assert!(
        mcp.try_answer(2, Duration::ZERO).is_none(),
        "still launching"
    );

    // Cancelled: the run is ended, its build with it, and the launch is never answered.
    mcp.cancel(2);
    let deadline = Instant::now() + Duration::from_secs(30);
    while alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(!alive(pid), "the build script was ended with the run");
    mcp.call(4, "app_status", "{}");
    let status = mcp.answer(4, Duration::from_secs(20));
    assert!(status.contains("No app"), "{status}");
    assert_eq!(mcp.try_answer(2, Duration::from_secs(1)), None);

    assert!(mcp.finish());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The device name of this computer, as `launch_app` takes it.
fn this_computer() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "macos",
        _ => "linux",
    }
}

/// **A cancelled `hot_reload` stops the rebuild it asked for** (milestone 859), and the
/// application that runs is left as it was. Before, the server stopped waiting but `frus run`
/// went on building, for as long as the build took.
///
/// The application is a plain program (a release build: no DevTools to wait for). Its build
/// script sleeps five minutes once a file `slow` exists, so the rebuild lasts as long as the
/// test needs it to. The launch asks for its progress, which the build's lines report.
#[test]
fn a_cancelled_hot_reload_abandons_the_rebuild_and_keeps_the_app() {
    let dir = scratch("abandon");
    let app = dir.join("plainapp");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(
        app.join("Cargo.toml"),
        "[package]\nname = \"plainapp\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(
        app.join("src/main.rs"),
        "fn main() {\n    std::thread::sleep(std::time::Duration::from_secs(600));\n}\n",
    )
    .unwrap();
    std::fs::write(
        app.join("build.rs"),
        r#"fn main() {
    println!("cargo:rerun-if-changed=slow");
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    if std::path::Path::new(&format!("{dir}/slow")).exists() {
        std::fs::write(format!("{dir}/build.pid"), std::process::id().to_string()).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(300));
    }
}
"#,
    )
    .unwrap();
    let target = dir.join("target");
    let mut mcp = Mcp::start(&app, &[("CARGO_TARGET_DIR", &target)]);
    mcp.call_with_progress(
        2,
        "launch_app",
        &format!(
            r#"{{"device":"{}","flags":["--no-hot","--release"],"wait_seconds":600}}"#,
            this_computer()
        ),
        "launch",
    );
    let launched = mcp.answer(2, Duration::from_secs(600));
    assert!(launched.contains("a release build"), "{launched}");
    let progress = mcp.progress("launch");
    assert!(
        progress.iter().any(|p| p.contains("Building and starting")),
        "the launch said how it was getting on: {progress:?}"
    );
    assert!(
        progress.len() >= 2,
        "and the build's lines with it: {progress:?}"
    );

    // The rebuild a reload asks for is under way: its build script has said who it is.
    std::fs::write(app.join("slow"), "").unwrap();
    mcp.call(3, "hot_reload", r#"{"wait_seconds":600}"#);
    let pid_file = app.join("build.pid");
    let deadline = Instant::now() + Duration::from_secs(300);
    while !pid_file.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    let pid: u32 = std::fs::read_to_string(&pid_file)
        .expect("the rebuild's build script ran")
        .trim()
        .parse()
        .unwrap();
    assert!(alive(pid));

    // Cancelled: the rebuild is abandoned, its build script with it, and the reload is never
    // answered.
    mcp.cancel(3);
    let deadline = Instant::now() + Duration::from_secs(30);
    while alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(!alive(pid), "the rebuild was stopped with the reload");
    assert_eq!(mcp.try_answer(3, Duration::from_secs(1)), None);

    // The application that ran before is still the one running, and the run says why nothing
    // changed.
    mcp.call(4, "app_status", "{}");
    let status = mcp.answer(4, Duration::from_secs(20));
    assert!(status.contains("running without DevTools"), "{status}");
    let deadline = Instant::now() + Duration::from_secs(20);
    let logs = loop {
        mcp.call(5, "get_logs", r#"{"limit":500}"#);
        let logs = mcp.answer(5, Duration::from_secs(20));
        if logs.contains("Reload abandoned") || Instant::now() > deadline {
            break logs;
        }
        std::thread::sleep(Duration::from_millis(300));
    };
    assert!(logs.contains("Reload abandoned"), "{logs}");

    assert!(mcp.finish());
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`run_tests` reports its progress** when the client asks (`_meta.progressToken`): a
/// notification as it starts, then the newest line `frus test` writes, before the answer.
#[test]
fn run_tests_reports_its_progress() {
    let dir = scratch("progress");
    let app = dir.join("testedapp");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(
        app.join("Cargo.toml"),
        "[package]\nname = \"testedapp\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(
        app.join("src/lib.rs"),
        "#[test]\nfn adds() {\n    std::thread::sleep(std::time::Duration::from_secs(2));\n    assert_eq!(1 + 1, 2);\n}\n",
    )
    .unwrap();
    let target = dir.join("target");
    let mut mcp = Mcp::start(&app, &[("CARGO_TARGET_DIR", &target)]);
    mcp.call_with_progress(2, "run_tests", "{}", "tests");
    let answer = mcp.answer(2, Duration::from_secs(300));
    assert!(answer.contains("succeeded"), "{answer}");
    let progress = mcp.progress("tests");
    assert!(
        progress
            .first()
            .is_some_and(|p| p.contains("Running frus test")),
        "{progress:?}"
    );
    assert!(
        progress.len() >= 2,
        "the lines said meanwhile: {progress:?}"
    );
    // Each notification's progress is larger than the one before.
    let numbers: Vec<f64> = progress
        .iter()
        .map(|p| {
            let at = p.find(r#""progress":"#).unwrap() + 11;
            let end = p[at..].find([',', '}']).unwrap() + at;
            p[at..end].parse().unwrap()
        })
        .collect();
    assert!(numbers.windows(2).all(|w| w[1] > w[0]), "{numbers:?}");
    // A call without a token hears nothing of the kind.
    mcp.call(3, "analyze", "{}");
    let _ = mcp.answer(3, Duration::from_secs(300));
    assert!(
        !mcp.early
            .iter()
            .any(|l| l.contains("notifications/progress")),
        "{:?}",
        mcp.early
    );

    assert!(mcp.finish());
    let _ = std::fs::remove_dir_all(&dir);
}

/// **Resources and prompts** through the program: the guides are listed and read, the
/// project is described, an unknown resource is an error, and a prompt comes back with its
/// arguments in it.
#[test]
fn resources_and_prompts_are_served() {
    let dir = scratch("resources");
    let app = dir.join("someapp");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(
        app.join("Cargo.toml"),
        "[package]\nname = \"someapp\"\nversion = \"0.3.0\"\nedition = \"2021\"\n\n[workspace]\n",
    )
    .unwrap();
    std::fs::write(app.join("src/lib.rs"), "").unwrap();
    let mut mcp = Mcp::start(&app, &[]);

    mcp.request(2, "resources/list", "{}");
    let list = mcp.answer(2, Duration::from_secs(20));
    for uri in [
        "frus://app/widget-tree",
        "frus://app/logs",
        "frus://app/screenshot",
        "frus://project",
        "frus://guide/README",
        "frus://guide/layout",
        "frus://guide/navigation",
    ] {
        assert!(
            list.contains(&format!(r#""uri":"{uri}""#)),
            "{uri} in {list}"
        );
    }
    mcp.request(3, "resources/templates/list", "{}");
    let templates = mcp.answer(3, Duration::from_secs(20));
    assert!(templates.contains("frus://guide/{name}"), "{templates}");

    mcp.request(4, "resources/read", r#"{"uri":"frus://guide/navigation"}"#);
    let guide = mcp.answer(4, Duration::from_secs(20));
    assert!(guide.contains("GoRouter"), "{guide}");
    assert!(guide.contains(r#""mimeType":"text/markdown""#), "{guide}");

    mcp.request(5, "resources/read", r#"{"uri":"frus://project"}"#);
    let project = mcp.answer(5, Duration::from_secs(20));
    assert!(project.contains("Package: someapp 0.3.0"), "{project}");
    assert!(project.contains("--- Cargo.toml ---"), "{project}");

    mcp.request(6, "resources/read", r#"{"uri":"frus://guide/nope"}"#);
    let missing = mcp.answer(6, Duration::from_secs(20));
    assert!(missing.contains(r#""code":-32002"#), "{missing}");

    // With no app running, an app resource says how to get one.
    mcp.request(7, "resources/read", r#"{"uri":"frus://app/widget-tree"}"#);
    let no_app = mcp.answer(7, Duration::from_secs(60));
    assert!(no_app.contains("launch_app"), "{no_app}");

    mcp.request(8, "prompts/list", "{}");
    let prompts = mcp.answer(8, Duration::from_secs(20));
    for name in [
        "diagnose_layout_overflow",
        "add_screen",
        "fix_build_errors",
        "check_ui_change",
    ] {
        assert!(prompts.contains(name), "{name} in {prompts}");
    }
    mcp.request(
        9,
        "prompts/get",
        r#"{"name":"add_screen","arguments":{"name":"Order details"}}"#,
    );
    let prompt = mcp.answer(9, Duration::from_secs(20));
    assert!(prompt.contains("/order-details"), "{prompt}");
    assert!(prompt.contains(r#""role":"user""#), "{prompt}");
    mcp.request(10, "prompts/get", r#"{"name":"check_ui_change"}"#);
    let refused = mcp.answer(10, Duration::from_secs(20));
    assert!(refused.contains(r#""code":-32602"#), "{refused}");

    assert!(mcp.finish());
    let _ = std::fs::remove_dir_all(&dir);
}
