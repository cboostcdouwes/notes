//! What the program serves: the page's files, the calls of the machine's gRPC interface as JSON,
//! and what is the panel's own.
//!
//! | Request | Answer |
//! |---|---|
//! | `GET /` and the page's files | The page. It fetches nothing from anywhere else. |
//! | `GET /panel.json` | What the page is told by this program and not by the machine: [`about`]. |
//! | `GET /schematic.svg` | The machine's drawing, where the program was given one. |
//! | `POST /api/<Call>` | That call of `machine.proto`, its message and its reply as JSON. A stream is answered with a line of JSON for each reply; where it ends with an error, the last line is `{"error": …}`. `Follow?page=<number>&browser=<number>` is a page's stream of readings: the page is open for as long as it holds one, and one `browser` has only so many. |
//! | `POST /page/stand_in` | Toggle a level at an interval for a page that is open, or stop: [`StandIn`]. |
//! | `POST /page/here` | A page says that it is there, so what toggles for it goes on; answered with how each of its levels fares. |
//!
//! What is not carried out is answered with an HTTP error and `{"code": …, "message": …}`, a gRPC
//! status: 502 for the machine's server's own, or for one that does not answer.

use crate::machine::Machine;
use crate::pages::{NoSuchPage, PAGES_OF_A_BROWSER, Pages, TooManyOfABrowser};
use crate::schematic::Schematic;
use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get, post};
use axum::{Json, Router};
use ethercat_grpc::version;
use ethercat_port::{axis_condition, axis_part, bus_target};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use std::convert::Infallible;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;
use tonic::Status;

const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const JAVASCRIPT: &str = "text/javascript; charset=utf-8";
const SVG: &str = "image/svg+xml; charset=utf-8";

/// What the browser may load and run for the page: its own files, and nothing written into
/// the page. A drawing or a name from a machine can then not run as script. No other page may
/// show this one inside itself, where a click meant for that page could command the machine.
const CONTENT_POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
                              img-src 'self' data:; object-src 'none'; base-uri 'none'; form-action 'none'; \
                              frame-ancestors 'none'";

/// The most replies of a stream that are sent in one piece; what is ready beyond it goes in the next.
const REPLIES_AT_ONCE: usize = 512;

/// What a machine's panel is started with.
#[derive(Debug, Clone)]
pub struct PanelOptions {
    /// The least time between two readings of one target that a page starts with.
    pub at_most_every: Duration,
    /// How long a level goes on toggling for a page that does not say it is there. A page says it
    /// every second; a wireless connection that is gone for a few seconds takes up to twice as
    /// long to carry anything again.
    pub there_within: Duration,
    /// The names a browser may reach the panel by, beside `localhost` and any IP address.
    pub host_names: Vec<String>,
    /// The machine's drawing.
    pub schematic: Option<Schematic>,
}

impl Default for PanelOptions {
    fn default() -> Self {
        PanelOptions {
            at_most_every: Duration::from_millis(20),
            there_within: Duration::from_secs(10),
            host_names: Vec::new(),
            schematic: None,
        }
    }
}

#[derive(Clone)]
struct Panel {
    machine: Machine,
    pages: Arc<Pages>,
}

/// The panel of the machine `machine`, to serve on any address.
pub fn panel(machine: Machine, options: PanelOptions) -> Router {
    let about = about(&machine, &options);
    let mut routes = Router::new()
        .route("/", file(HTML, include_str!("../page/index.html")))
        .route("/panel.css", file(CSS, include_str!("../page/panel.css")))
        .route("/panel.js", file(JAVASCRIPT, include_str!("../page/panel.js")))
        .route("/messages.mjs", file(JAVASCRIPT, include_str!("../page/messages.mjs")))
        .route("/numbers.mjs", file(JAVASCRIPT, include_str!("../page/numbers.mjs")))
        .route("/schematic.css", file(CSS, include_str!("../page/schematic.css")))
        .route("/panel.json", get(|| async { Json(about) }))
        .route("/api/:call", post(call))
        .route("/page/stand_in", post(stand_in))
        .route("/page/here", post(here));
    if let Some(schematic) = options.schematic {
        routes = routes.route("/schematic.svg", file(SVG, schematic.svg()));
    }
    let host_names: Arc<[String]> = options.host_names.into();
    routes
        .with_state(Panel { machine, pages: Arc::new(Pages::new(options.there_within)) })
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
            (StatusCode::MISDIRECTED_REQUEST, why).into_response()
        }
    }
}

fn file(kind: &'static str, text: &str) -> MethodRouter<Panel> {
    let text: Arc<str> = text.into();
    let headers = [
        (header::CONTENT_TYPE, HeaderValue::from_static(kind)),
        (header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CONTENT_POLICY)),
    ];
    get(move || async move { (headers, text.to_string()) })
}

/// What the page is told by this program: where the machine's server is, the version of the
/// interface it calls it with, the rate a page starts at, whether there is a drawing, and the names
/// every machine's targets go by, from the crate that defines them.
fn about(machine: &Machine, options: &PanelOptions) -> Value {
    json!({
        "server": machine.address(),
        "panel_version": version::current(),
        "at_most_every_ms": options.at_most_every.as_millis() as u64,
        "schematic": options.schematic.is_some(),
        "names": {
            "axis_part": {
                "position": axis_part::POSITION,
                "speed": axis_part::SPEED,
                "torque": axis_part::TORQUE,
                "move_end": axis_part::MOVE_END,
                "held": axis_part::HELD,
                "fault_code": axis_part::FAULT_CODE,
                "safe_torque_off": axis_part::SAFE_TORQUE_OFF,
                "move_speed": axis_part::MOVE_SPEED,
                "move_acceleration": axis_part::MOVE_ACCELERATION,
            },
            "axis_condition": {
                "drive_fault": axis_condition::DRIVE_FAULT,
            },
            "bus": {
                "control_loss": bus_target::CONTROL_LOSS,
                "cycle_longest": bus_target::CYCLE_LONGEST,
                "prefix": bus_prefix(),
            },
        },
    })
}

/// What the name of every target about the ring and the cycle starts with: the part of the
/// exchange level's name up to its first dot, with the dot.
fn bus_prefix() -> &'static str {
    let name = bus_target::EXCHANGE_FAILED;
    name.find('.').map_or(name, |dot| &name[..=dot])
}

fn told(status: &Status) -> Value {
    json!({ "code": format!("{:?}", status.code()), "message": status.message() })
}

fn not_carried_out(answer: StatusCode, status: Status) -> Response {
    (answer, Json(told(&status))).into_response()
}

#[derive(Debug, Deserialize)]
struct ForPage {
    /// The number the page gave itself, no other page's.
    page: Option<u64>,
    /// A number every page of one browser gives, and no page of another.
    browser: Option<u64>,
}

async fn call(
    State(Panel { machine, pages }): State<Panel>,
    Path(name): Path<String>,
    Query(ForPage { page, browser }): Query<ForPage>,
    Json(message): Json<Value>,
) -> Response {
    let Some(call) = machine.call(&name) else {
        return not_carried_out(StatusCode::NOT_FOUND, Status::unimplemented("the interface has no such call"));
    };
    let message = match call.message(message) {
        Ok(message) => message,
        Err(why) => return not_carried_out(StatusCode::BAD_REQUEST, Status::invalid_argument(why.to_string())),
    };
    if !call.is_followed() {
        return match call.answered(message).await {
            Ok(reply) => Json(reply).into_response(),
            Err(status) => not_carried_out(StatusCode::BAD_GATEWAY, status),
        };
    }
    let open = match page.map(|page| pages.open(page, browser)).transpose() {
        Ok(open) => open,
        Err(TooManyOfABrowser) => {
            let why = format!("this browser shows {PAGES_OF_A_BROWSER} other pages of the panel; close one of them");
            return not_carried_out(StatusCode::TOO_MANY_REQUESTS, Status::resource_exhausted(why));
        }
    };
    let replies = match call.followed(message).await {
        Ok(replies) => replies,
        Err(status) => return not_carried_out(StatusCode::BAD_GATEWAY, status),
    };
    let lines = replies.ready_chunks(REPLIES_AT_ONCE).map(move |replies| {
        // The page is open until it leaves, or the replies end: then this is dropped.
        let _open = &open;
        let line = |reply: Result<Value, Status>| {
            let line = reply.unwrap_or_else(|status| json!({ "error": told(&status) }));
            format!("{line}\n")
        };
        Ok::<String, Infallible>(replies.into_iter().map(line).collect())
    });
    Body::from_stream(lines).into_response()
}

/// The answer to a page whose stream of readings is not open.
fn page_gone(_: NoSuchPage) -> Response {
    not_carried_out(StatusCode::NOT_FOUND, Status::not_found("this page's stream of readings is not open"))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct StandIn {
    page: u64,
    target: String,
    /// The time between two toggles; absent or 0 stops the toggling.
    every_ms: Option<u64>,
}

async fn stand_in(State(panel): State<Panel>, Json(asked): Json<StandIn>) -> Response {
    let every = asked.every_ms.filter(|every| *every > 0).map(Duration::from_millis);
    match panel.pages.stand_in(asked.page, &panel.machine, asked.target, every) {
        Ok(()) => Json(json!({})).into_response(),
        Err(gone) => page_gone(gone),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Here {
    page: u64,
}

async fn here(State(panel): State<Panel>, Json(Here { page }): Json<Here>) -> Response {
    match panel.pages.is_there(page) {
        Ok(levels) => Json(levels).into_response(),
        Err(gone) => page_gone(gone),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bus_target_named_by_the_port_starts_with_the_bus_prefix() {
        for name in bus_target::ALL {
            assert!(name.starts_with(bus_prefix()), "{name}");
        }
        assert!(bus_prefix().ends_with('.'));
    }
}
