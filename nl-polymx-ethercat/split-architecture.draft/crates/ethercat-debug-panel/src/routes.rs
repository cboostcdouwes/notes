//! What the program serves: the page's files, and the page's JSON interface to the machine.
//!
//! | Request | Answer |
//! |---|---|
//! | `GET /` and the page's files | The page. It fetches nothing from anywhere else. |
//! | `GET /api/description` | The machine's description, whether this program may command, the page's views in their order, and what the drawing names that the machine lacks. |
//! | `GET /api/readings` | Server-sent events, for so many pages of one `browser` at a time: `page` (the page's number and the machine's boot id), `readings` (what changed), `fresh` (every reading with its freshness, at an interval), `standing_in` (a toggled level's commands start or stop being applied, or the toggling ended), `ended` (the machine's server ended the stream). |
//! | `POST /api/commands` | One group of commands; answered at its outcome. |
//! | `POST /api/stand_in` | Toggle a level at an interval for a page, or stop. |
//! | `POST /api/here` | A page says that it is there: what toggles for it goes on. |
//! | `POST /api/rate` | How often a page takes a target's reading, from now on. |
//! | `POST /api/object/read`, `/api/object/write` | An object of a device's dictionary. |
//! | `GET /api/schematic` | The machine's drawing, where the program was given one. |

use crate::json::{self, RequestedCommand};
use crate::machine::Machine;
use crate::pages::{NoSuchPage, Opened, Pages, STREAMS_OF_A_BROWSER, Told, TooManyOfABrowser};
use crate::schematic::Schematic;
use axum::extract::{Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use ethercat_grpc::proto::{ObjectRequest, ObjectWrite};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use std::convert::Infallible;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

const PAGE: &str = include_str!("../page/index.html");
const STYLE: &str = include_str!("../page/panel.css");
const SCRIPT: &str = include_str!("../page/panel.js");
const DRAWING_STYLE: &str = include_str!("../page/schematic.css");

/// What the browser may load and run for the page: its own files, and nothing written into
/// the page. A drawing or a name from a machine can then not run as script. No other page may
/// show this one inside itself, where a click meant for that page could command the machine.
const CONTENT_POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
                              img-src 'self' data:; object-src 'none'; base-uri 'none'; form-action 'none'; \
                              frame-ancestors 'none'";

/// The most readings one event carries; what is ready beyond it goes in the next.
const READINGS_PER_EVENT: usize = 512;

/// What a machine's panel is started with.
#[derive(Debug, Clone)]
pub struct PanelOptions {
    /// The least time between two readings of one target that a page is sent, until the page
    /// asks for another.
    pub at_most_every: Duration,
    /// How often a page gets every reading with its freshness. The stream of changes does not
    /// say when a reading stops being fresh.
    pub freshness_every: Duration,
    /// The names a browser may reach the panel by, beside `localhost` and any IP address.
    pub host_names: Vec<String>,
    /// The machine's drawing.
    pub schematic: Option<Schematic>,
}

impl Default for PanelOptions {
    fn default() -> Self {
        PanelOptions {
            at_most_every: Duration::from_millis(20),
            freshness_every: Duration::from_secs(1),
            host_names: Vec::new(),
            schematic: None,
        }
    }
}

/// How many freshness events in a row a page may miss before it is no longer there. A wireless
/// connection that is gone for a few seconds takes up to twice as long to carry anything again.
const THERE_FOR_EVENTS: u32 = 10;

struct Panel {
    machine: Machine,
    options: PanelOptions,
    pages: Pages,
}

/// The panel of the machine `machine`, to serve on any address.
pub fn panel(machine: Machine, options: PanelOptions) -> Router {
    let host_names: Arc<[String]> = options.host_names.clone().into();
    let pages = Pages::new(THERE_FOR_EVENTS * options.freshness_every);
    let panel = Panel { machine, options, pages };
    Router::new()
        .route("/", get(page))
        .route("/panel.css", get(|| async { file("text/css; charset=utf-8", STYLE) }))
        .route("/panel.js", get(|| async { file("text/javascript; charset=utf-8", SCRIPT) }))
        .route("/schematic.css", get(|| async { file("text/css; charset=utf-8", DRAWING_STYLE) }))
        .route("/api/description", get(description))
        .route("/api/readings", get(readings))
        .route("/api/commands", post(commands))
        .route("/api/stand_in", post(stand_in))
        .route("/api/here", post(here))
        .route("/api/rate", post(rate))
        .route("/api/object/read", post(read_object))
        .route("/api/object/write", post(write_object))
        .route("/api/schematic", get(schematic))
        .with_state(Arc::new(panel))
        .layer(middleware::from_fn_with_state(host_names, asked_of_this_program))
}

/// Refuses a request that names another host than this program's: an IP address, this computer
/// itself, or one of `host_names`. A page from elsewhere whose name was made to lead here would
/// otherwise command the machine as this program's own page does. A request that names none is
/// no browser's.
async fn asked_of_this_program(State(host_names): State<Arc<[String]>>, request: Request, next: Next) -> Response {
    let named = request.headers().get(header::HOST).map(|host| host.to_str().unwrap_or_default());
    let known = named.is_none_or(|host| {
        // With or without a port; an IPv6 address is in brackets.
        let name = match host.rsplit_once(':') {
            Some((name, port)) if port.bytes().all(|digit| digit.is_ascii_digit()) => name,
            _ => host,
        };
        let address = name.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>();
        address.is_ok() || name == "localhost" || host_names.iter().any(|own| own == name)
    });
    match known {
        true => next.run(request).await,
        false => {
            let why = "the panel is not served under this name; start it with --host-name to add one";
            (StatusCode::MISDIRECTED_REQUEST, Json(json!({ "outcome": "failed", "why": why }))).into_response()
        }
    }
}

fn file(kind: &'static str, text: &'static str) -> Response {
    ([(header::CONTENT_TYPE, HeaderValue::from_static(kind))], text).into_response()
}

async fn page() -> Response {
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8")),
        (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CONTENT_POLICY)),
    ];
    (headers, PAGE).into_response()
}

async fn schematic(State(panel): State<Arc<Panel>>) -> Response {
    match &panel.options.schematic {
        Some(schematic) => {
            let kind = HeaderValue::from_static("image/svg+xml; charset=utf-8");
            ([(header::CONTENT_TYPE, kind)], schematic.svg().to_owned()).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// A call that did not reach the machine's server, or that it did not carry out.
fn unanswered(status: &tonic::Status) -> Response {
    (StatusCode::BAD_GATEWAY, Json(json::failed(status))).into_response()
}

async fn description(State(panel): State<Arc<Panel>>) -> Response {
    let described = match panel.machine.describe().await {
        Ok(described) => described,
        Err(status) => return unanswered(&status),
    };
    // A server that does not answer the question is one this program does not command.
    let welcome = panel.machine.welcome().await.unwrap_or_default();
    let described_targets: Vec<String> = described.targets.iter().map(|target| target.name.clone()).collect();
    let views = json::views(panel.options.schematic.is_some(), described.object_access);
    let mut described = json::description(&described, &welcome, &panel.machine);
    described["views"] = json!(views);
    // What the drawing names and the machine does not have, for the page to say so.
    let lacking: Vec<&String> = match &panel.options.schematic {
        Some(schematic) => {
            let has = |name: &String| described_targets.iter().any(|target| target == name);
            schematic.targets().iter().filter(|name| !has(name)).collect()
        }
        None => Vec::new(),
    };
    described["schematic_lacks"] = json!(lacking);
    described["at_most_every_ms"] = json!(panel.options.at_most_every.as_millis() as u64);
    described["at_most_every_ms_highest"] = json!(panel.options.freshness_every.as_millis() as u64);
    Json(described).into_response()
}

fn event(name: &str, data: Value) -> Event {
    Event::default().event(name).data(data.to_string())
}

fn standing_in(told: &Told) -> Value {
    json!({
        "target": told.target,
        "every_ms": told.every.as_millis() as u64,
        "applied": told.applied,
        "ended": told.silent_for.is_some(),
        "silent_ms": told.silent_for.map(|silent| silent.as_millis() as u64),
    })
}

/// One page's stream, until the page leaves or the machine's server ends it.
async fn stream(panel: Arc<Panel>, browser: Option<u64>, to_page: mpsc::Sender<Event>) {
    let ended = |why: Value| event("ended", why);
    let opened = panel.pages.open(browser, panel.options.at_most_every);
    let Opened { number, mut tells, mut at_most_every } = match opened {
        Ok(opened) => opened,
        Err(TooManyOfABrowser) => {
            let why = format!("this browser shows {STREAMS_OF_A_BROWSER} other pages of the panel; close one of them");
            let _ = to_page.send(ended(json!({ "outcome": "failed", "why": why }))).await;
            return;
        }
    };
    let result: Result<(), Event> = async {
        let sent = |event: Event| {
            let to_page = to_page.clone();
            async move { to_page.send(event).await.map_err(|_| ended(json!({ "why": "the page left" }))) }
        };
        let described = panel.machine.describe().await.map_err(|status| ended(json::failed(&status)))?;
        sent(event("page", json!({ "page": number, "boot_id": described.boot_id.to_string() }))).await?;
        let names: Vec<String> = described.targets.iter().map(|target| target.name.clone()).collect();
        let machine = &panel.machine;
        let followed = |at_most_every: Duration| {
            let names = names.clone();
            async move {
                let follow = machine.follow(names, at_most_every).await;
                Ok(follow.map_err(|status| ended(json::failed(&status)))?.ready_chunks(READINGS_PER_EVENT))
            }
        };
        let asked = *at_most_every.borrow_and_update();
        let mut changes = followed(asked).await?;
        let mut freshness = tokio::time::interval(panel.options.freshness_every);
        loop {
            tokio::select! {
                _ = to_page.closed() => return Ok(()),
                changed = changes.next() => {
                    let Some(changed) = changed else {
                        return Err(ended(json!({ "outcome": "failed", "why": "the machine's server ended the stream" })));
                    };
                    let mut readings = Vec::with_capacity(changed.len());
                    for told in changed {
                        readings.push(json::told(&told.map_err(|status| ended(json::failed(&status)))?));
                    }
                    sent(event("readings", Value::Array(readings))).await?;
                }
                _ = freshness.tick() => {
                    let read = panel.machine.read(names.clone()).await.map_err(|status| ended(json::failed(&status)))?;
                    let readings: Vec<Value> = read.readings.iter().map(json::told).collect();
                    sent(event("fresh", Value::Array(readings))).await?;
                }
                Some(told) = tells.recv() => sent(event("standing_in", standing_in(&told))).await?,
                // The page asked for its readings at another rate: they are followed anew.
                Ok(()) = at_most_every.changed() => {
                    let asked = *at_most_every.borrow_and_update();
                    changes = followed(asked).await?;
                }
            }
        }
    }
    .await;
    if let Err(last) = result {
        let _ = to_page.send(last).await;
    }
    panel.pages.close(number);
}

#[derive(Debug, Deserialize)]
struct FromBrowser {
    /// A number every page of one browser gives, and no page of another.
    browser: Option<u64>,
}

async fn readings(
    State(panel): State<Arc<Panel>>,
    Query(FromBrowser { browser }): Query<FromBrowser>,
) -> Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>> {
    let (to_page, events) = mpsc::channel(32);
    tokio::spawn(stream(panel, browser, to_page));
    Sse::new(ReceiverStream::new(events).map(Ok)).keep_alive(KeepAlive::default())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestedCommands {
    commands: Vec<RequestedCommand>,
}

async fn commands(State(panel): State<Arc<Panel>>, Json(requested): Json<RequestedCommands>) -> Response {
    let group = requested.commands.iter().map(RequestedCommand::message).collect();
    match panel.machine.command(group).await {
        Ok(outcome) => Json(json::outcome(&outcome)).into_response(),
        Err(status) => unanswered(&status),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StandIn {
    page: u64,
    target: String,
    /// The time between two toggles; absent or 0 stops the toggling.
    every_ms: Option<u64>,
}

async fn stand_in(State(panel): State<Arc<Panel>>, Json(asked): Json<StandIn>) -> Response {
    let every = asked.every_ms.filter(|every| *every > 0).map(Duration::from_millis);
    match panel.pages.stand_in(asked.page, &panel.machine, &asked.target, every) {
        Ok(()) => Json(json!({ "standing_in": every.is_some() })).into_response(),
        Err(NoSuchPage) => page_gone(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Here {
    page: u64,
}

async fn here(State(panel): State<Arc<Panel>>, Json(Here { page }): Json<Here>) -> Response {
    match panel.pages.is_there(page) {
        Ok(()) => Json(json!({ "here": true })).into_response(),
        Err(NoSuchPage) => page_gone(),
    }
}

/// The answer to a page whose stream of readings is not open.
fn page_gone() -> Response {
    let gone = json!({ "outcome": "failed", "why": "this page's stream of readings is not open" });
    (StatusCode::NOT_FOUND, Json(gone)).into_response()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Rate {
    page: u64,
    /// The least time between two readings of one target.
    at_most_every_ms: u64,
}

/// The shortest time between two readings of one target a page can ask for. The longest is
/// `PanelOptions::freshness_every`: a page gets every reading at that interval anyway.
const SHORTEST_BETWEEN_READINGS: Duration = Duration::from_millis(1);

async fn rate(State(panel): State<Arc<Panel>>, Json(asked): Json<Rate>) -> Response {
    let at_most_every = Duration::from_millis(asked.at_most_every_ms);
    if !(SHORTEST_BETWEEN_READINGS..=panel.options.freshness_every).contains(&at_most_every) {
        let why = format!(
            "at_most_every_ms is from {} to {}",
            SHORTEST_BETWEEN_READINGS.as_millis(),
            panel.options.freshness_every.as_millis()
        );
        return (StatusCode::BAD_REQUEST, Json(json!({ "outcome": "failed", "why": why }))).into_response();
    }
    match panel.pages.read_at_most_every(asked.page, at_most_every) {
        Ok(()) => Json(json!({ "at_most_every_ms": asked.at_most_every_ms })).into_response(),
        Err(NoSuchPage) => page_gone(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Object {
    device: u32,
    index: u32,
    subindex: u32,
    /// The bytes to write, in the order the device takes them.
    #[serde(default)]
    data: Vec<u8>,
}

async fn read_object(State(panel): State<Arc<Panel>>, Json(object): Json<Object>) -> Response {
    let asked = ObjectRequest { device: object.device, index: object.index, subindex: object.subindex };
    match panel.machine.read_object(asked).await {
        Ok(reply) => Json(json::device_reply(&reply)).into_response(),
        Err(status) => unanswered(&status),
    }
}

async fn write_object(State(panel): State<Arc<Panel>>, Json(object): Json<Object>) -> Response {
    let Object { device, index, subindex, data } = object;
    match panel.machine.write_object(ObjectWrite { device, index, subindex, data }).await {
        Ok(reply) => Json(json::device_reply(&reply)).into_response(),
        Err(status) => unanswered(&status),
    }
}
