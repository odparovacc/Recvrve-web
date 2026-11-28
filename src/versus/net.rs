//! The network side of versus mode: creating a room (one HTTPS request) and a room's
//! WebSocket connection.
//!
//! In the browser a connection is a task on the page with the browser's own WebSocket, so
//! the UI never waits on the network. The app sends [`ClientMsg`]s through a
//! [`Connection`] and gets [`NetEvent`]s back. When the connection drops, the task
//! reconnects by itself (with the seat token, so a guest keeps its seat), a few times with
//! growing pauses; refusals from the server (unknown room, bad key, seat taken, ...) end it
//! at once.
//!
//! The browser checks the server's certificate. Messages from the server are size-limited
//! and checked in full (see [`ServerMsg::parse`]) before the app sees them.

use std::time::Duration;

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;

use super::protocol::{Auth, ClientMsg, CreateRequest, Created, ServerMsg, Settings, VERSION, You};
use super::{LinkKind, parse_link, socket_url};
use crate::web::sleep;

/// The largest message accepted from the server (a state is a few KiB).
const MAX_MESSAGE: usize = 64 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);
const PING_EVERY: Duration = Duration::from_secs(25);
/// Pauses before reconnecting, in order; after the last the connection is given up.
const BACKOFF_SECS: [u64; 6] = [1, 2, 4, 8, 15, 30];

/// What the connection tells the app.
#[derive(Clone, Debug, PartialEq)]
pub enum NetEvent {
    /// The server accepted the hello. `token`: a guest's new seat token.
    Welcome {
        you: You,
        token: Option<String>,
    },
    State(Box<super::protocol::State>),
    /// A refused request; the connection stays.
    Error(String),
    /// The connection dropped and is being made again (attempt number).
    Reconnecting(usize),
    /// The connection is over for good, and why.
    Ended(String),
}

enum Outgoing {
    Msg(ClientMsg),
    Stop,
}

/// Sends to a room's connection. Dropping every clone stops it.
#[derive(Clone)]
pub struct Connection {
    tx: UnboundedSender<Outgoing>,
}

impl Connection {
    pub fn send(&self, msg: ClientMsg) {
        let _ = self.tx.send(Outgoing::Msg(msg));
    }

    /// Closes the connection (after sending what was queued).
    pub fn stop(&self) {
        let _ = self.tx.send(Outgoing::Stop);
    }
}

impl PartialEq for Connection {
    fn eq(&self, other: &Self) -> bool {
        self.tx.same_channel(&other.tx)
    }
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Connection")
    }
}

// ---------------------------------------------------------------------------------------
// Creating a room

/// Creates a room on `origin` (from `super::server_origin`). Checks the answer before
/// returning it.
pub async fn create_room(origin: &str, name: &str, settings: &Settings) -> Result<Created, String> {
    let body = serde_json::to_string(&CreateRequest {
        v: VERSION,
        name,
        settings,
    })
    .map_err(|e| e.to_string())?;
    let response = crate::web::fetch(
        "POST",
        &format!("{origin}/v1/rooms"),
        &[("Content-Type", "application/json")],
        Some(body),
        TIMEOUT,
        16 * 1024,
    )
    .await
    .map_err(|e| format!("The versus server could not be reached: {e}"))?;
    let status = response.status;
    let text = response.body;
    if status != 201 {
        let why = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.get("error")?.as_str().map(str::to_string))
            .map(|e| {
                e.chars()
                    .filter(|c| !c.is_control())
                    .take(200)
                    .collect::<String>()
            })
            .unwrap_or_else(|| format!("HTTP {status}"));
        return Err(format!("The server refused to create the room: {why}"));
    }
    let created: Created = serde_json::from_str(&text)
        .map_err(|_| "The server sent a malformed answer.".to_string())?;
    let join = parse_link(&created.join, origin);
    let watch = parse_link(&created.watch, origin);
    let token_ok =
        created.token.len() == 32 && created.token.bytes().all(|b| b.is_ascii_hexdigit());
    match (join, watch) {
        (Ok(j), Ok(w))
            if created.v == VERSION
                && token_ok
                && j.kind == LinkKind::Join
                && w.kind == LinkKind::Watch
                && j.room == created.room
                && w.room == created.room =>
        {
            Ok(created)
        }
        _ => Err("The server sent a malformed answer.".into()),
    }
}

// ---------------------------------------------------------------------------------------
// The browser's WebSocket, as a stream of events

enum WsEvent {
    Open,
    Text(String),
    /// Closed, with the close code (1006 when the connection just dropped).
    Close(u16),
}

struct Ws {
    socket: web_sys::WebSocket,
    events: UnboundedReceiver<WsEvent>,
    _handlers: (
        Closure<dyn FnMut()>,
        Closure<dyn FnMut(web_sys::MessageEvent)>,
        Closure<dyn FnMut(web_sys::CloseEvent)>,
    ),
}

impl Ws {
    fn open(url: &str) -> Option<Ws> {
        let socket = web_sys::WebSocket::new(url).ok()?;
        let (tx, events) = unbounded_channel();
        let on_open = {
            let tx = tx.clone();
            Closure::<dyn FnMut()>::new(move || {
                let _ = tx.send(WsEvent::Open);
            })
        };
        let on_message = {
            let tx = tx.clone();
            Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
                // Binary messages aren't part of the protocol.
                if let Some(text) = e.data().as_string() {
                    let _ = tx.send(WsEvent::Text(text));
                }
            })
        };
        let on_close = Closure::<dyn FnMut(web_sys::CloseEvent)>::new(move |e: web_sys::CloseEvent| {
            let _ = tx.send(WsEvent::Close(e.code()));
        });
        socket.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        socket.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        socket.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        Some(Ws {
            socket,
            events,
            _handlers: (on_open, on_message, on_close),
        })
    }

    fn send(&self, text: &str) -> bool {
        self.socket.send_with_str(text).is_ok()
    }

    fn close(&self) {
        let _ = self.socket.close();
    }
}

impl Drop for Ws {
    fn drop(&mut self) {
        self.socket.set_onopen(None);
        self.socket.set_onmessage(None);
        self.socket.set_onclose(None);
        let _ = self.socket.close();
    }
}

// ---------------------------------------------------------------------------------------
// The room connection

/// Connects to `room` on `origin` as `auth` (with a display name), as a task of its own.
pub fn connect(
    origin: String,
    room: String,
    auth: Auth,
    name: Option<String>,
) -> (Connection, UnboundedReceiver<NetEvent>) {
    let (tx, rx) = unbounded_channel();
    let (events_tx, events_rx) = unbounded_channel();
    crate::web::spawn_local(run(socket_url(&origin, &room), auth, name, rx, events_tx));
    (Connection { tx }, events_rx)
}

/// How one connection ended.
enum Over {
    /// The app asked to stop.
    Stopped,
    /// For good, and why.
    Fatal(String),
    /// Dropped: worth connecting again.
    Dropped,
}

async fn run(
    url: String,
    mut auth: Auth,
    name: Option<String>,
    mut rx: UnboundedReceiver<Outgoing>,
    events: UnboundedSender<NetEvent>,
) {
    let mut attempt = 0;
    loop {
        match once(&url, &mut auth, &name, &mut rx, &events, &mut attempt).await {
            Over::Stopped => return,
            Over::Fatal(why) => {
                let _ = events.send(NetEvent::Ended(why));
                return;
            }
            Over::Dropped => {
                let Some(&pause) = BACKOFF_SECS.get(attempt) else {
                    let _ = events.send(NetEvent::Ended(
                        "Lost the connection to the versus server.".into(),
                    ));
                    return;
                };
                attempt += 1;
                let _ = events.send(NetEvent::Reconnecting(attempt));
                // Wait, but stop at once if the app asks to.
                let pause = sleep(Duration::from_secs(pause));
                tokio::pin!(pause);
                loop {
                    tokio::select! {
                        biased;
                        out = rx.recv() => match out {
                            None | Some(Outgoing::Stop) => return,
                            // Requests made while disconnected are dropped: the server's
                            // next state is what counts.
                            Some(Outgoing::Msg(_)) => {}
                        },
                        _ = &mut pause => break,
                    }
                }
            }
        }
    }
}

/// Why the server closed the connection, for people; `None` when it is worth trying
/// again.
fn close_reason(code: u16) -> Option<&'static str> {
    Some(match code {
        1000 => "The room has ended.",
        1008 => "The server refused a message from this app.",
        4001 => "The link or seat is no longer valid.",
        4002 => "Someone already joined this room.",
        4003 => "This seat connected from somewhere else.",
        4004 => "The versus server speaks another version: update Recvrve.",
        4005 => "The room is full.",
        _ => return None,
    })
}

async fn once(
    url: &str,
    auth: &mut Auth,
    name: &Option<String>,
    rx: &mut UnboundedReceiver<Outgoing>,
    events: &UnboundedSender<NetEvent>,
    attempt: &mut usize,
) -> Over {
    let Some(mut ws) = Ws::open(url) else {
        return Over::Fatal("The versus server's address is not valid.".into());
    };
    // Until it opens (the browser doesn't tell why a connection was refused).
    {
        let timeout = sleep(TIMEOUT);
        tokio::pin!(timeout);
        tokio::select! {
            biased;
            e = ws.events.recv() => match e {
                Some(WsEvent::Open) => {}
                Some(WsEvent::Close(code)) => {
                    return close_reason(code).map_or(Over::Dropped, |why| Over::Fatal(why.into()));
                }
                _ => return Over::Dropped,
            },
            _ = &mut timeout => return Over::Dropped,
        }
    }
    let hello = ClientMsg::Hello {
        v: VERSION,
        auth: auth.clone(),
        name: name.clone(),
    };
    let Ok(text) = serde_json::to_string(&hello) else {
        return Over::Fatal("Could not write the hello.".into());
    };
    if !ws.send(&text) {
        return Over::Dropped;
    }
    loop {
        let ping = sleep(PING_EVERY);
        tokio::pin!(ping);
        tokio::select! {
            biased;
            incoming = ws.events.recv() => match incoming {
                Some(WsEvent::Text(text)) => {
                    if text.len() > MAX_MESSAGE {
                        ws.close();
                        return Over::Fatal("The versus server sent a message that is too large.".into());
                    }
                    if text == "pong" {
                        continue;
                    }
                    match ServerMsg::parse(&text) {
                        Ok(ServerMsg::Welcome { you, token, .. }) => {
                            *attempt = 0;
                            // A guest's seat token replaces the join key, so reconnecting
                            // keeps the seat (the join key only works once).
                            if let Some(t) = &token {
                                *auth = Auth::Seat(t.clone());
                            }
                            let _ = events.send(NetEvent::Welcome { you, token });
                        }
                        Ok(ServerMsg::State(state)) => {
                            let _ = events.send(NetEvent::State(state));
                        }
                        Ok(ServerMsg::Error { message, .. }) => {
                            let _ = events.send(NetEvent::Error(message));
                        }
                        Err(why) => {
                            ws.close();
                            return Over::Fatal(format!("The versus server sent something invalid: {why}."));
                        }
                    }
                }
                Some(WsEvent::Close(code)) => {
                    return close_reason(code).map_or(Over::Dropped, |why| Over::Fatal(why.into()));
                }
                Some(WsEvent::Open) => {}
                None => return Over::Dropped,
            },
            out = rx.recv() => match out {
                Some(Outgoing::Msg(msg)) => {
                    let Ok(text) = serde_json::to_string(&msg) else { continue };
                    if !ws.send(&text) {
                        return Over::Dropped;
                    }
                }
                None | Some(Outgoing::Stop) => {
                    ws.close();
                    return Over::Stopped;
                }
            },
            _ = &mut ping => {
                if !ws.send("ping") {
                    return Over::Dropped;
                }
            }
        }
    }
}

