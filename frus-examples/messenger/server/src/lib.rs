//! The messenger's server: plain HTTP, everything in memory, no database and no password. It is
//! made to try the application with on one's own network, not to be put on the Internet.
//!
//! News is asked for with a request the server keeps open until there is some ("long polling"):
//! `GET /events`. Each person's events are numbered, so an application that was closed
//! for a day asks for what came after the last one it saw, and nothing else is needed to catch
//! up.

pub mod hub;
pub mod push;

use std::io::{self, Read};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::Duration;

use messenger_protocol::{Join, Media, Outgoing, PushAddress, PushKey, Receipts, Typing};
use serde::{de::DeserializeOwned, Serialize};
use tiny_http::{Header, Method, Request, Response, ResponseBox};

use hub::{File, Hub, Notice, Refusal, ECHO};
use push::{Failure, Pusher};

/// How long a request for news waits. Under the half minute after which some networks forget a
/// connection nothing goes through.
const WAIT: Duration = Duration::from_secs(25);
const LARGEST_FILE: u64 = 100 * 1024 * 1024;
const LARGEST_JSON: u64 = 256 * 1024;

/// A server that runs until it is dropped.
pub struct Server {
    http: Arc<tiny_http::Server>,
    hub: Arc<Hub>,
    stopped: Arc<AtomicBool>,
    accepting: Option<JoinHandle<()>>,
}

impl Server {
    /// Listens on `address`; port 0 takes a free one.
    pub fn start(address: SocketAddr) -> io::Result<Self> {
        let http = Arc::new(tiny_http::Server::http(address).map_err(io::Error::other)?);
        let (told, notices) = mpsc::channel();
        let hub = Arc::new(Hub::new(told));
        let pusher = Arc::new(Pusher::default());
        let stopped = Arc::new(AtomicBool::new(false));
        {
            let (hub, pusher) = (Arc::downgrade(&hub), pusher.clone());
            // Ends with the hub, which holds the other end.
            std::thread::spawn(move || {
                for notice in notices {
                    let Some(hub) = hub.upgrade() else { break };
                    let pusher = pusher.clone();
                    // A thread each: a push service that is slow holds nobody else's back.
                    std::thread::spawn(move || tell(&hub, &pusher, &notice));
                }
            });
        }
        let accepting = {
            let (http, hub, stopped) = (http.clone(), hub.clone(), stopped.clone());
            std::thread::spawn(move || {
                while !stopped.load(Ordering::Acquire) {
                    let Ok(request) = http.recv() else { continue };
                    let (hub, pusher) = (hub.clone(), pusher.clone());
                    // A thread each: most of them wait for news.
                    std::thread::spawn(move || serve(&hub, &pusher, request));
                }
            })
        };
        Ok(Self {
            http,
            hub,
            stopped,
            accepting: Some(accepting),
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.http.server_addr().to_ip().expect("an IP address")
    }

    pub fn hub(&self) -> &Hub {
        &self.hub
    }

    /// Serves until the program ends.
    pub fn join(mut self) {
        if let Some(accepting) = self.accepting.take() {
            let _ = accepting.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        self.http.unblock();
        if let Some(accepting) = self.accepting.take() {
            let _ = accepting.join();
        }
    }
}

/// Tells someone's devices. A network may be away for a moment: it tries again, twice.
fn tell(hub: &Hub, pusher: &Pusher, notice: &Notice) {
    for address in &notice.addresses {
        for pause in [Some(2), Some(10), None] {
            match (pusher.send(address, &notice.text), pause) {
                (Ok(()), _) => {}
                (Err(Failure::Gone), _) => hub.forget(address),
                (Err(Failure::Service(_)), Some(pause)) => {
                    std::thread::sleep(Duration::from_secs(pause));
                    continue;
                }
                (Err(why), _) => eprintln!("a notification did not go: {why:?}"),
            }
            break;
        }
    }
}

fn serve(hub: &Arc<Hub>, pusher: &Pusher, mut request: Request) {
    let mut response = answer(hub, pusher, &mut request).unwrap_or_else(|refusal| {
        let code = match refusal {
            Refusal::Invalid => 400,
            Refusal::Unknown => 401,
            Refusal::NotFound => 404,
        };
        Response::empty(code).boxed()
    });
    // A page is served from another address than this server's: the browser asks whether it may
    // read the answers.
    for (name, value) in [
        ("Access-Control-Allow-Origin", "*"),
        (
            "Access-Control-Allow-Headers",
            "authorization, content-type, range",
        ),
        ("Access-Control-Allow-Methods", "GET, POST"),
        ("Access-Control-Max-Age", "86400"),
    ] {
        response.add_header(header(name, value));
    }
    // The other side may have gone meanwhile.
    let _ = request.respond(response);
}

fn answer(hub: &Arc<Hub>, pusher: &Pusher, request: &mut Request) -> Result<ResponseBox, Refusal> {
    let url = request.url().to_owned();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let method = request.method().clone();
    if method == Method::Options {
        return Ok(Response::empty(204).boxed());
    }
    if let (Method::Get, Some(id)) = (&method, path.strip_prefix("/media/")) {
        return Ok(part(&*hub.file(id)?, field(request, "Range")));
    }
    if (&method, path) == (&Method::Get, "/push") {
        return Ok(json(&PushKey {
            key: pusher.public_key(),
        }));
    }
    if (&method, path) == (&Method::Post, "/join") {
        return Ok(json(&hub.join(&read::<Join>(request)?.name)?));
    }

    let authorization = field(request, "Authorization").unwrap_or_default();
    let token = authorization.strip_prefix("Bearer ").unwrap_or_default();
    let me = hub.person(token)?;
    match (&method, path) {
        (Method::Get, "/events") => {
            let number = |name: &str| -> Option<u64> {
                let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
                pairs.find(|(key, _)| *key == name)?.1.parse().ok()
            };
            let after = number("after").unwrap_or(0);
            let shown = number("writing").unwrap_or(0) as u32;
            Ok(json(&hub.news(&me, after, shown, WAIT)?))
        }
        (Method::Post, "/messages") => {
            let message = hub.send(&me, read::<Outgoing>(request)?)?;
            if message.to == ECHO {
                let (hub, message) = (hub.clone(), message.clone());
                std::thread::spawn(move || hub.echo(&message, Duration::from_millis(900)));
            }
            Ok(json(&message))
        }
        (Method::Post, "/receipts") => {
            hub.receipts(&me, read::<Receipts>(request)?);
            Ok(Response::empty(204).boxed())
        }
        (Method::Post, "/typing") => {
            hub.typing(&me, &read::<Typing>(request)?.to);
            Ok(Response::empty(204).boxed())
        }
        (Method::Post, "/push") => {
            let address = read::<PushAddress>(request)?.address;
            if !address.as_deref().is_none_or(Pusher::accepts) {
                return Err(Refusal::Invalid);
            }
            hub.reach(token, address);
            Ok(Response::empty(204).boxed())
        }
        (Method::Post, "/media") => {
            let mime =
                field(request, "Content-Type").unwrap_or_else(|| "application/octet-stream".into());
            let bytes = body(request, LARGEST_FILE)?;
            if bytes.is_empty() {
                return Err(Refusal::Invalid);
            }
            Ok(json(&Media {
                id: hub.keep(File { mime, bytes }),
            }))
        }
        _ => Err(Refusal::NotFound),
    }
}

/// The part of `file` a player asks for with `Range`, or all of it. A browser does not let a
/// video be moved through without it.
fn part(file: &File, range: Option<String>) -> ResponseBox {
    let total = file.bytes.len();
    let asked = range.map(|range| bounds(&range, total));
    let (code, bytes, place) = match asked {
        None | Some(Bounds::Everything) => (200, &file.bytes[..], None),
        Some(Bounds::Part(from, to)) => (
            206,
            &file.bytes[from..=to],
            Some(format!("bytes {from}-{to}/{total}")),
        ),
        Some(Bounds::Outside) => (416, &[][..], Some(format!("bytes */{total}"))),
    };
    let mut response = Response::from_data(bytes)
        .with_status_code(code)
        // With its length, rather than in pieces: a player wants to know it.
        .with_chunked_threshold(usize::MAX)
        .with_header(header("Content-Type", &file.mime))
        .with_header(header("Accept-Ranges", "bytes"))
        // A media never changes: its name is its own.
        .with_header(header(
            "Cache-Control",
            "private, max-age=31536000, immutable",
        ));
    if let Some(place) = place {
        response.add_header(header("Content-Range", &place));
    }
    response.boxed()
}

#[derive(Debug, PartialEq)]
enum Bounds {
    Everything,
    Part(usize, usize),
    Outside,
}

/// `bytes=0-499`, `bytes=500-` and `bytes=-500`. Several parts at once are answered with the
/// whole, which is allowed.
fn bounds(range: &str, total: usize) -> Bounds {
    let Some((from, to)) = range
        .strip_prefix("bytes=")
        .and_then(|range| range.split_once('-'))
    else {
        return Bounds::Everything;
    };
    let last = total.saturating_sub(1);
    let (from, to) = match (from.parse::<usize>(), to.parse::<usize>()) {
        (Ok(from), Ok(to)) if from <= to => (from, to.min(last)),
        (Ok(from), Err(_)) if to.is_empty() => (from, last),
        (Err(_), Ok(0)) if from.is_empty() => return Bounds::Outside,
        (Err(_), Ok(count)) if from.is_empty() => (total.saturating_sub(count), last),
        _ => return Bounds::Everything,
    };
    match from < total {
        true => Bounds::Part(from, to),
        false => Bounds::Outside,
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value)
        .unwrap_or_else(|()| Header::from_bytes("X-Refused", "1").expect("a plain header"))
}

fn field(request: &Request, name: &'static str) -> Option<String> {
    let mut headers = request.headers().iter();
    let found = headers.find(|header| header.field.equiv(name))?;
    Some(found.value.as_str().to_owned())
}

fn body(request: &mut Request, most: u64) -> Result<Vec<u8>, Refusal> {
    let mut bytes = Vec::new();
    let read = request.as_reader().take(most + 1).read_to_end(&mut bytes);
    match read {
        Ok(_) if bytes.len() as u64 <= most => Ok(bytes),
        _ => Err(Refusal::Invalid),
    }
}

fn read<T: DeserializeOwned>(request: &mut Request) -> Result<T, Refusal> {
    serde_json::from_slice(&body(request, LARGEST_JSON)?).map_err(|_| Refusal::Invalid)
}

fn json<T: Serialize>(value: &T) -> ResponseBox {
    let bytes = serde_json::to_vec(value).expect("the protocol's types are plain data");
    Response::from_data(bytes)
        .with_header(header("Content-Type", "application/json"))
        .with_header(header("Cache-Control", "no-store"))
        .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_is_kept_within_the_file() {
        assert_eq!(bounds("bytes=0-4", 10), Bounds::Part(0, 4));
        assert_eq!(bounds("bytes=4-", 10), Bounds::Part(4, 9));
        assert_eq!(bounds("bytes=4-900", 10), Bounds::Part(4, 9));
        assert_eq!(bounds("bytes=-3", 10), Bounds::Part(7, 9));
        assert_eq!(bounds("bytes=-30", 10), Bounds::Part(0, 9));
        assert_eq!(bounds("bytes=10-", 10), Bounds::Outside);
        assert_eq!(bounds("bytes=-0", 10), Bounds::Outside);
        for odd in [
            "bytes=5-4",
            "bytes=a-b",
            "bytes=0-1,4-5",
            "lines=0-4",
            "bytes=-",
        ] {
            assert_eq!(bounds(odd, 10), Bounds::Everything, "{odd}");
        }
    }
}
