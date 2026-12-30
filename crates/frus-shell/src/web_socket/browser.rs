// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! The WebSocket on the Web: the browser's own.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{BinaryType, CloseEvent, MessageEvent};

use super::{WebSocketClose, WebSocketError, WebSocketMessage, WebSocketOptions};

#[derive(Default)]
struct End {
    closing: Cell<bool>,
    closed: RefCell<Option<WebSocketClose>>,
    error: RefCell<Option<WebSocketError>>,
}

pub(super) struct Engine {
    socket: web_sys::WebSocket,
    messages: async_channel::Receiver<WebSocketMessage>,
    protocol: Option<String>,
    end: Rc<End>,
    /// What the browser calls, for as long as the connection lives.
    _heard: Heard,
}

struct Heard {
    socket: web_sys::WebSocket,
    _open: Closure<dyn FnMut()>,
    _message: Closure<dyn FnMut(MessageEvent)>,
    _close: Closure<dyn FnMut(CloseEvent)>,
}

impl Drop for Heard {
    /// Also when connecting is given up: the browser calls nothing that is gone.
    fn drop(&mut self) {
        self.socket.set_onopen(None);
        self.socket.set_onmessage(None);
        self.socket.set_onclose(None);
        let _ = self.socket.close_with_code(1000);
    }
}

fn said(error: &JsValue) -> String {
    error
        .dyn_ref::<js_sys::Error>()
        .map_or_else(|| format!("{error:?}"), |error| error.message().into())
}

impl Engine {
    pub async fn connect(options: WebSocketOptions) -> Result<Self, WebSocketError> {
        // A browser now takes https:// and relative addresses too, which nothing else does.
        let scheme = options.url.split_once("://").map(|(scheme, _)| scheme);
        if !scheme.is_some_and(|s| s.eq_ignore_ascii_case("ws") || s.eq_ignore_ascii_case("wss")) {
            let why = format!("\"{}\" does not begin with ws:// or wss://", options.url);
            return Err(WebSocketError::Invalid(why));
        }
        if let Some((name, _)) = options.headers.first() {
            let why = format!("a browser cannot send the header \"{name}\" with a WebSocket");
            return Err(WebSocketError::Invalid(why));
        }
        let protocols = js_sys::Array::new();
        for name in &options.protocols {
            protocols.push(&JsValue::from_str(name));
        }
        let socket = web_sys::WebSocket::new_with_str_sequence(&options.url, &protocols)
            .map_err(|why| WebSocketError::Invalid(said(&why)))?;
        socket.set_binary_type(BinaryType::Arraybuffer);

        let (opened, open) = async_channel::bounded::<()>(1);
        let (sender, messages) = async_channel::unbounded();
        let end = Rc::new(End::default());
        let on_open = {
            let opened = opened.clone();
            Closure::<dyn FnMut()>::new(move || {
                let _ = opened.try_send(());
            })
        };
        let on_message = {
            let sender = sender.clone();
            Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
                let data = event.data();
                let message = match data.as_string() {
                    Some(text) => WebSocketMessage::Text(text),
                    None => WebSocketMessage::Binary(js_sys::Uint8Array::new(&data).to_vec()),
                };
                let _ = sender.try_send(message);
            })
        };
        let on_close = {
            let end = end.clone();
            Closure::<dyn FnMut(CloseEvent)>::new(move |event: CloseEvent| {
                end.closing.set(true);
                if event.was_clean() {
                    *end.closed.borrow_mut() = Some(WebSocketClose {
                        // 1005 is the browser's way to say that there was none.
                        code: Some(event.code()).filter(|code| *code != 1005),
                        reason: event.reason(),
                    });
                } else {
                    // The browser keeps the reason to itself, for the console.
                    let why = "the connection could not be made, or was lost";
                    *end.error.borrow_mut() = Some(WebSocketError::Connection(why.into()));
                }
                sender.close();
                opened.close();
            })
        };
        socket.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        socket.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        socket.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        let heard = Heard {
            socket: socket.clone(),
            _open: on_open,
            _message: on_message,
            _close: on_close,
        };

        let time = i32::try_from(options.connect_timeout.as_millis()).unwrap_or(i32::MAX);
        let late = {
            let open = open.clone();
            Closure::once(move || {
                open.close();
            })
        };
        let window = web_sys::window().ok_or(WebSocketError::Closed)?;
        let timer = window
            .set_timeout_with_callback_and_timeout_and_arguments_0(
                late.as_ref().unchecked_ref(),
                time,
            )
            .map_err(|why| WebSocketError::Connection(said(&why)))?;
        let answered = open.recv().await;
        window.clear_timeout_with_handle(timer);
        if answered.is_err() {
            let why = end.error.borrow_mut().take();
            return Err(why.unwrap_or_else(|| {
                WebSocketError::Connection("the server did not answer in time".into())
            }));
        }
        Ok(Self {
            protocol: Some(socket.protocol()).filter(|name| !name.is_empty()),
            socket,
            messages,
            end,
            _heard: heard,
        })
    }

    pub async fn next(&self) -> Option<Result<WebSocketMessage, WebSocketError>> {
        match self.messages.recv().await {
            Ok(message) => Some(Ok(message)),
            Err(_) => self.end.error.borrow_mut().take().map(Err),
        }
    }

    pub fn send(&self, message: WebSocketMessage) -> Result<(), WebSocketError> {
        if !self.is_open() {
            return Err(WebSocketError::Closed);
        }
        match message {
            WebSocketMessage::Text(text) => self.socket.send_with_str(&text),
            WebSocketMessage::Binary(bytes) => self.socket.send_with_u8_array(&bytes),
        }
        .map_err(|_| WebSocketError::Closed)
    }

    pub fn close(&self, code: u16, reason: &str) {
        self.end.closing.set(true);
        let _ = self.socket.close_with_code_and_reason(code, reason);
    }

    pub fn buffered_amount(&self) -> usize {
        self.socket.buffered_amount() as usize
    }

    pub fn is_open(&self) -> bool {
        !self.end.closing.get() && self.socket.ready_state() == web_sys::WebSocket::OPEN
    }

    pub fn protocol(&self) -> Option<&str> {
        self.protocol.as_deref()
    }

    pub fn close_reason(&self) -> Option<WebSocketClose> {
        self.end.closed.borrow().clone()
    }
}
