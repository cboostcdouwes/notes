//! How a call says which session it is for, and how its answer carries the receipt 0.0.5's
//! clients read: both in the call's metadata.

use super::api_version;
use super::sessions::{Authority, Place, Receipt, SessionRefusal, Sessions, valid_id};
use ethercat_grpc::{VERSION_KEY, version};
use tonic::{Request, Response, Status};

const SESSION_ID: &str = "x-session-id";
const BOOT_ID: &str = "x-server-boot-id";
const GENERATION: &str = "x-session-generation";
const REVISION: &str = "x-ownership-revision";
const OWNED_OUTPUTS: &str = "x-owned-outputs";
const DESIRED_REVISION: &str = "x-desired-output-revision";
const TRANSMITTED_REVISION: &str = "x-transmitted-output-revision";

fn stated<'a, T>(request: &'a Request<T>, key: &str) -> Result<&'a str, Status> {
    let value = request.metadata().get(key).and_then(|value| value.to_str().ok());
    let value = value.filter(|value| !value.is_empty());
    value.ok_or_else(|| Status::failed_precondition(format!("missing or invalid {key}")))
}

/// The session id a call states, where its version may command.
pub(super) fn identity<T>(request: &Request<T>) -> Result<&str, Status> {
    if !version::compatible(stated(request, VERSION_KEY)?, api_version()) {
        return Err(Status::failed_precondition(format!("incompatible API: server {}", api_version())));
    }
    let id = stated(request, SESSION_ID)?;
    match valid_id(id) {
        true => Ok(id),
        false => Err(Status::invalid_argument("a session id is 1 to 128 visible ASCII characters")),
    }
}

/// The session a call states it is for.
pub(super) fn authority<T>(request: &Request<T>) -> Result<Authority, Status> {
    let id = identity(request)?.to_owned();
    let boot_id = stated(request, BOOT_ID)?.to_owned();
    let generation = stated(request, GENERATION)?.parse().ok().filter(|generation| *generation != 0);
    let generation = generation.ok_or_else(|| Status::failed_precondition("invalid session generation"))?;
    Ok(Authority { id, boot_id, generation })
}

pub(super) fn refused(refusal: SessionRefusal) -> Status {
    match refusal {
        SessionRefusal::IdNotUsable => Status::invalid_argument("invalid or already registered session id"),
        SessionRefusal::Unknown => Status::failed_precondition(
            "session expired, closed, or belongs to another server boot; explicitly open a new session",
        ),
        SessionRefusal::TooMany => Status::resource_exhausted("the most sessions there can be are open"),
    }
}

fn listed(places: &[Place]) -> String {
    let places: Vec<String> = places.iter().map(|(device, channel)| format!("{device}:{channel}")).collect();
    places.join(",")
}

/// The answer `value` with the session's receipt.
pub(super) fn answered<T>(value: T, sessions: &Sessions, receipt: &Receipt) -> Response<T> {
    let mut response = Response::new(value);
    for (key, value) in [
        (BOOT_ID, sessions.boot_id().to_owned()),
        (GENERATION, receipt.generation.to_string()),
        (REVISION, receipt.revision.to_string()),
        (OWNED_OUTPUTS, listed(&receipt.owns)),
        (DESIRED_REVISION, receipt.commanded.to_string()),
        (TRANSMITTED_REVISION, receipt.commanded.to_string()),
    ] {
        let value = value.parse().expect("digits and separators");
        response.metadata_mut().insert(key, value);
    }
    response
}
