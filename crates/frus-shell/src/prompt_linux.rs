// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The two questions a security key leaves to the application on Linux (milestone 1029): its
//! PIN, and which of its accounts to use. They are asked with a program the desktop has:
//! `pinentry`, made for secrets, or `kdialog` or `zenity`. The PIN comes back through a pipe,
//! never on a command line, where every program could read it.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use crate::fido2::{wipe, Pin};

/// Why a question has no answer.
#[derive(Debug, PartialEq)]
pub(crate) enum NoAnswer {
    /// The person closed it.
    Closed,
    /// What was typed cannot be a PIN.
    Unfit,
    /// No program could ask it.
    NoProgram,
}

/// The windows `pinentry` comes with; the plain name last, which may be the one for terminals.
const PINENTRIES: [&str; 7] = [
    "pinentry-gnome3",
    "pinentry-qt",
    "pinentry-qt6",
    "pinentry-qt5",
    "pinentry-gtk",
    "pinentry-gtk-2",
    "pinentry-fltk",
];

fn folders() -> Vec<PathBuf> {
    #[cfg(test)]
    if let Some(folder) = crate::passkeys_linux::tests::programs() {
        return vec![folder];
    }
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect()
}

fn program(name: &str) -> Option<PathBuf> {
    folders()
        .into_iter()
        .map(|folder| folder.join(name))
        .find(|path| path.is_file())
}

/// Whether windows can be opened at all: `kdialog` and `zenity` fail without a screen as if
/// they had been closed.
fn has_screen() -> bool {
    let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    cfg!(test) || set("WAYLAND_DISPLAY") || set("DISPLAY")
}

/// `kdialog` and `zenity`, the desktop's own first.
fn dialogs() -> Vec<(bool, PathBuf)> {
    if !has_screen() {
        return Vec::new();
    }
    let kde = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| desktop.contains("KDE"));
    let order = match kde {
        true => ["kdialog", "zenity"],
        false => ["zenity", "kdialog"],
    };
    order
        .into_iter()
        .filter_map(|name| Some((name == "kdialog", program(name)?)))
        .collect()
}

/// A program that asks, ended with the question whatever happens.
struct Asking(Child);

impl Asking {
    /// Ends the program and those it started: `pinentry` is a script on some systems, and what
    /// it runs would keep the pipe open.
    fn end(&mut self) {
        // SAFETY: a plain call. The group is the program's own, and still exists: the program
        // is waited for only once.
        unsafe { libc::kill(-(self.0.id() as libc::pid_t), libc::SIGKILL) };
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            self.end();
            let _ = self.0.wait();
        }
    }
}

fn start(command: &mut Command) -> Option<Asking> {
    let started = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn();
    match started {
        Ok(child) => Some(Asking(child)),
        Err(e) => {
            log::warn!("passkeys: {:?} does not start: {e}", command.get_program());
            None
        }
    }
}

/// Waits for `f`, which reads what a program writes, unless `over` says to stop: the program
/// then ends, and with it the reading.
fn until<T: Send>(
    asking: &mut Asking,
    over: &dyn Fn() -> bool,
    f: impl FnOnce() -> T + Send,
) -> Option<T> {
    std::thread::scope(|scope| {
        let reading = scope.spawn(f);
        let mut stopped = false;
        while !reading.is_finished() {
            if !stopped && over() {
                stopped = true;
                asking.end();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        reading.join().ok().filter(|_| !stopped)
    })
}

/// Asks for the key's PIN: `text` says what for, or what was wrong with the last one.
pub(crate) fn ask_pin(title: &str, text: &str, over: &dyn Fn() -> bool) -> Result<Pin, NoAnswer> {
    let last = program("pinentry");
    let pinentries = PINENTRIES.iter().filter_map(|name| program(name));
    if has_screen() {
        for path in pinentries {
            match pinentry(path, title, text, over) {
                Err(NoAnswer::NoProgram) => {}
                answer => return answer,
            }
        }
    }
    for (kdialog, path) in dialogs() {
        let mut command = Command::new(path);
        command.args(["--title", title]);
        match kdialog {
            true => command.args(["--password", text]),
            false => command.args(["--entry", "--hide-text", "--text", text]),
        };
        match answer(&mut command, over) {
            Err(NoAnswer::NoProgram) => {}
            Err(closed) => return Err(closed),
            Ok(typed) => return Pin::new(typed).ok_or(NoAnswer::Unfit),
        }
    }
    match last {
        Some(path) => pinentry(path, title, text, over),
        None => Err(NoAnswer::NoProgram),
    }
}

/// What `kdialog` or `zenity` writes, without the end of the line.
fn answer(command: &mut Command, over: &dyn Fn() -> bool) -> Result<Vec<u8>, NoAnswer> {
    let mut asking = start(command).ok_or(NoAnswer::NoProgram)?;
    let mut out = asking.0.stdout.take().ok_or(NoAnswer::NoProgram)?;
    let read = until(&mut asking, over, move || {
        // No copy of a PIN is left behind by a buffer that grows.
        let mut typed = Vec::with_capacity(4096);
        let mut chunk = [0u8; 256];
        while let Ok(n @ 1..) = out.read(&mut chunk) {
            if typed.len() + n <= typed.capacity() {
                typed.extend_from_slice(&chunk[..n]);
            }
            wipe(&mut chunk);
        }
        typed
    });
    let Some(mut typed) = read else {
        return Err(NoAnswer::Closed);
    };
    let status = asking.0.wait().ok().and_then(|status| status.code());
    if status != Some(0) {
        wipe(&mut typed);
        // 1 is the button that cancels; anything else, a program that failed.
        return Err(match status {
            Some(1) => NoAnswer::Closed,
            _ => NoAnswer::NoProgram,
        });
    }
    if typed.last() == Some(&b'\n') {
        typed.pop();
    }
    Ok(typed)
}

/// A text on a line of `pinentry`'s protocol.
fn escaped(text: &str) -> String {
    text.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

/// What `pinentry` escaped on a line.
fn unescaped(line: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(line.len());
    let mut rest = line;
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        let digits = match (byte, after) {
            (b'%', [a, b, ..]) => (*a as char).to_digit(16).zip((*b as char).to_digit(16)),
            _ => None,
        };
        match digits {
            Some((high, low)) => {
                out.push((high * 16 + low) as u8);
                rest = &after[2..];
            }
            None => out.push(byte),
        }
    }
    out
}

/// What `pinentry` answers to a line.
enum Said {
    Ok(Vec<u8>),
    /// An error, by its number.
    Err(u32),
    Gone,
}

fn pinentry(
    path: PathBuf,
    title: &str,
    text: &str,
    over: &dyn Fn() -> bool,
) -> Result<Pin, NoAnswer> {
    let mut command = Command::new(path);
    let mut asking = start(&mut command).ok_or(NoAnswer::NoProgram)?;
    let mut input = asking.0.stdin.take().ok_or(NoAnswer::NoProgram)?;
    let output = asking.0.stdout.take().ok_or(NoAnswer::NoProgram)?;
    let lines = [
        format!("SETTITLE {}", escaped(title)),
        format!("SETDESC {}", escaped(text)),
        "SETPROMPT PIN:".to_string(),
        "GETPIN".to_string(),
    ];
    let said = until(&mut asking, over, move || {
        let mut output = BufReader::new(output);
        let mut hear = || {
            let mut data = Vec::new();
            loop {
                let mut line = Vec::with_capacity(1024);
                if !matches!(output.read_until(b'\n', &mut line), Ok(1..)) {
                    return Said::Gone;
                }
                let text = line.strip_suffix(b"\n").unwrap_or(&line);
                if let Some(value) = text.strip_prefix(b"D ") {
                    data = unescaped(value);
                    wipe(&mut line);
                } else if text.starts_with(b"OK") {
                    return Said::Ok(data);
                } else if let Some(why) = text.strip_prefix(b"ERR ") {
                    let why = String::from_utf8_lossy(why);
                    let number = why.split(' ').next().and_then(|n| n.parse().ok());
                    return Said::Err(number.unwrap_or(0));
                }
            }
        };
        // Its greeting.
        let mut last = hear();
        for line in lines {
            if matches!(last, Said::Gone) || writeln!(input, "{line}").is_err() {
                return Said::Gone;
            }
            last = hear();
        }
        let _ = writeln!(input, "BYE");
        last
    });
    // GPG_ERR_CANCELED and GPG_ERR_FULLY_CANCELED, under the number of the program.
    const CLOSED: [u32; 2] = [99, 198];
    match said {
        None => Err(NoAnswer::Closed),
        Some(Said::Ok(pin)) => Pin::new(pin).ok_or(NoAnswer::Unfit),
        Some(Said::Err(why)) if CLOSED.contains(&(why & 0xffff)) => Err(NoAnswer::Closed),
        Some(_) => Err(NoAnswer::NoProgram),
    }
}

/// `names`, each on one line and unlike the others.
fn distinct(names: &[String]) -> Vec<String> {
    let mut distinct: Vec<String> = Vec::new();
    for name in names {
        let name: String = name
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let mut unlike = name.clone();
        let mut n = 1;
        while distinct.contains(&unlike) {
            n += 1;
            unlike = format!("{name} ({n})");
        }
        distinct.push(unlike);
    }
    distinct
}

/// Asks which of `names` to use.
pub(crate) fn choose(
    title: &str,
    text: &str,
    names: &[String],
    over: &dyn Fn() -> bool,
) -> Result<usize, NoAnswer> {
    let names = distinct(names);
    for (kdialog, path) in dialogs() {
        let mut command = Command::new(path);
        command.args(["--title", title]);
        match kdialog {
            true => command.args(["--menu", text]),
            // One column, found again by its text: `zenity` 4 miscounts them once one is hidden.
            false => command.args([
                "--list",
                "--text",
                text,
                "--column=Account",
                "--hide-header",
            ]),
        };
        // The names are the server's: one that starts with a dash is not an option.
        command.arg("--");
        for (i, name) in names.iter().enumerate() {
            if kdialog {
                command.arg(i.to_string());
            }
            command.arg(name);
        }
        match answer(&mut command, over) {
            Err(NoAnswer::NoProgram) => {}
            Err(closed) => return Err(closed),
            Ok(chosen) => {
                let chosen = String::from_utf8_lossy(&chosen);
                let found = match kdialog {
                    true => chosen.trim().parse().ok().filter(|n| *n < names.len()),
                    false => names.iter().position(|name| *name == chosen),
                };
                // Accepted with nothing chosen.
                return found.ok_or(NoAnswer::Closed);
            }
        }
    }
    Err(NoAnswer::NoProgram)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinentrys_lines_are_escaped_both_ways() {
        assert_eq!(escaped("50 %\nnow"), "50 %25%0Anow");
        assert_eq!(unescaped(b"12%2534%0a"), b"12%34\n");
        assert_eq!(unescaped(b"5%"), b"5%");
        assert_eq!(unescaped(b"5%zz"), b"5%zz");
    }

    #[test]
    fn accounts_of_the_same_name_are_told_apart() {
        let names = ["ada", "ada", "a\nb", "ada (2)"].map(String::from);
        let distinct = distinct(&names);
        assert_eq!(distinct, ["ada", "ada (2)", "a b", "ada (2) (2)"]);
    }
}
