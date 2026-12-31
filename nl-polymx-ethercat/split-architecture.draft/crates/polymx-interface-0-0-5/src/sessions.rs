//! 0.0.5's sessions. A client opens one, keeps it with heartbeats and commands, and is credited
//! with the outputs and axes it commanded last. Nothing below this interface knows of them: a
//! session that ends leaves its outputs and axes as they are. Every session ends when the server
//! loses control of the machine, since nothing a client commanded is in effect after that.

use super::machine::number;
use crate::QUIET_MS;
use ethercat_frontend::{Clients, FollowedReadings};
use ethercat_port::{CommandId, bus_target};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// An output's or an axis's place, as 0.0.5 names what a session owns: the device's ring
/// position and the channel. An axis is on channel 0.
pub(crate) type Place = (u16, u32);

/// How long a session that is credited with something stays without a sign of its client.
const LEASE: Duration = Duration::from_millis(QUIET_MS as u64);
/// The same, for a session that is credited with nothing.
const IDLE_LEASE: Duration = Duration::from_secs(60);
/// How many sessions there can be at a time.
const MOST_SESSIONS: usize = 256;

/// The most characters a session's id has.
const LONGEST_ID: usize = 128;

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= LONGEST_ID && id.bytes().all(|byte| byte.is_ascii_graphic())
}

/// What a call states to act for a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Authority {
    pub id: String,
    pub boot_id: String,
    pub generation: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SessionRefusal {
    /// The id is no id, or a session has it.
    IdNotUsable,
    /// The session expired, was closed, or is of another run of the server.
    Unknown,
    TooMany,
}

/// What an answer tells of the session it was for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Receipt {
    pub generation: u64,
    /// Goes up with everything that happens to any session.
    pub revision: u64,
    /// In ascending order.
    pub owns: Vec<Place>,
    /// The revision of the last command, which was on the wire when it was credited.
    pub commanded: u64,
}

pub(crate) struct SessionShown {
    pub id: String,
    pub generation: u64,
    pub age: Duration,
    pub owns: Vec<Place>,
}

struct Session {
    id: String,
    last_seen: Instant,
}

/// Who commanded a place last.
#[derive(Clone, Copy)]
struct LastCommand {
    generation: u64,
    command: CommandId,
}

#[derive(Default)]
struct State {
    /// By generation.
    sessions: BTreeMap<u64, Session>,
    owners: BTreeMap<Place, LastCommand>,
    last_generation: u64,
    revision: u64,
    commanded: u64,
    /// The least time a session that owned something had left when it was looked at.
    closest_margin: Option<Duration>,
}

impl State {
    fn bump(&mut self) -> u64 {
        self.revision += 1;
        self.revision
    }

    fn owned_by(&self, generation: u64) -> Vec<Place> {
        let owned = self.owners.iter().filter(|(_, last)| last.generation == generation);
        owned.map(|(place, _)| *place).collect()
    }

    fn receipt(&self, generation: u64) -> Receipt {
        Receipt { generation, revision: self.revision, owns: self.owned_by(generation), commanded: self.commanded }
    }

    fn end(&mut self, generation: u64) {
        self.sessions.remove(&generation);
        self.owners.retain(|_, last| last.generation != generation);
        self.bump();
    }

    fn end_expired(&mut self, now: Instant) {
        let mut expired = Vec::new();
        for (generation, session) in &self.sessions {
            let owns = self.owned_by(*generation);
            let lease = if owns.is_empty() { IDLE_LEASE } else { LEASE };
            let left = lease.saturating_sub(now.saturating_duration_since(session.last_seen));
            if left.is_zero() {
                expired.push((*generation, owns));
            } else if !owns.is_empty() {
                self.closest_margin = Some(self.closest_margin.map_or(left, |least| least.min(left)));
            }
        }
        for (generation, owns) in expired {
            match owns.is_empty() {
                true => tracing::info!(generation, "0.0.5 session expired"),
                false => {
                    tracing::warn!(generation, "0.0.5 session expired; its outputs and axes stay as they are: {owns:?}")
                }
            }
            self.end(generation);
        }
    }
}

fn control_losses(clients: &Clients) -> FollowedReadings {
    let control_loss = clients.description().target(bus_target::CONTROL_LOSS).expect("every machine has it");
    clients.follow(&[control_loss], Duration::ZERO)
}

/// Every session of the server's run.
pub(crate) struct Sessions {
    boot_id: String,
    state: Mutex<State>,
}

impl Sessions {
    pub fn new(boot_id: String) -> Sessions {
        Sessions { boot_id, state: Mutex::default() }
    }

    pub fn boot_id(&self) -> &str {
        &self.boot_id
    }

    pub fn lease_ms(&self) -> u64 {
        QUIET_MS.into()
    }

    /// The state with every session that expired by `now` ended.
    fn at(&self, now: Instant) -> std::sync::MutexGuard<'_, State> {
        let mut state = self.state.lock().expect("no holder panics");
        state.end_expired(now);
        state
    }

    fn known(&self, state: &State, authority: &Authority) -> Result<(), SessionRefusal> {
        let session = state.sessions.get(&authority.generation);
        let known = authority.boot_id == self.boot_id && session.is_some_and(|session| session.id == authority.id);
        known.then_some(()).ok_or(SessionRefusal::Unknown)
    }

    pub fn open(&self, id: &str, now: Instant) -> Result<Receipt, SessionRefusal> {
        let mut state = self.at(now);
        if !valid_id(id) || state.sessions.values().any(|session| session.id == id) {
            return Err(SessionRefusal::IdNotUsable);
        }
        if state.sessions.len() >= MOST_SESSIONS {
            return Err(SessionRefusal::TooMany);
        }
        state.last_generation += 1;
        let generation = state.last_generation;
        state.sessions.insert(generation, Session { id: id.into(), last_seen: now });
        state.bump();
        Ok(state.receipt(generation))
    }

    /// A sign of the session's client.
    pub fn renew(&self, authority: &Authority, now: Instant) -> Result<Receipt, SessionRefusal> {
        let mut state = self.at(now);
        self.known(&state, authority)?;
        state.sessions.get_mut(&authority.generation).expect("known").last_seen = now;
        state.bump();
        Ok(state.receipt(authority.generation))
    }

    /// Credits the session with the places a command of its reached. A place that a later
    /// command reached stays with the session that sent that one: ids go up in the order the
    /// commands were queued, and their outcomes can be seen in another order.
    pub fn credit(
        &self,
        authority: &Authority,
        places: &[Place],
        command: CommandId,
        now: Instant,
    ) -> Result<Receipt, SessionRefusal> {
        let mut state = self.at(now);
        self.known(&state, authority)?;
        let generation = authority.generation;
        for place in places {
            let last = state.owners.entry(*place).or_insert(LastCommand { generation, command });
            if last.command <= command {
                *last = LastCommand { generation, command };
            }
        }
        state.sessions.get_mut(&generation).expect("known").last_seen = now;
        state.commanded = state.bump();
        Ok(state.receipt(generation))
    }

    /// Ends the session and tells what it was credited with. One of this run that ended before
    /// is ended again without effect.
    pub fn close(&self, authority: &Authority, now: Instant) -> Result<Receipt, SessionRefusal> {
        let mut state = self.at(now);
        let generation = authority.generation;
        let ended_before = authority.boot_id == self.boot_id
            && (1..=state.last_generation).contains(&generation)
            && !state.sessions.contains_key(&generation);
        if ended_before {
            return Ok(state.receipt(generation));
        }
        self.known(&state, authority)?;
        let owns = state.owned_by(generation);
        state.end(generation);
        Ok(Receipt { owns, ..state.receipt(generation) })
    }

    /// Ends every session because the server lost control of the machine.
    fn end_with_control(&self, now: Instant) {
        let mut state = self.at(now);
        let sessions: Vec<u64> = state.sessions.keys().copied().collect();
        for generation in sessions {
            let owns = state.owned_by(generation);
            tracing::warn!(generation, "0.0.5 session ended with the control of the machine: {owns:?}");
            state.end(generation);
        }
    }

    /// Ends the sessions at each loss of control from now on, on a thread of its own that ends
    /// with the realtime part.
    pub fn end_at_each_control_loss(self: &Arc<Self>, clients: &Clients) {
        let causes = control_losses(clients);
        let (sessions, clients) = (self.clone(), clients.clone());
        let watching = move || sessions.end_at_the_losses_told(&clients, causes);
        let thread = std::thread::Builder::new().name("control losses".into());
        thread.spawn(watching).expect("the system starts a thread");
    }

    /// Ends the sessions at each loss that `causes` tells of. Where that fell behind, a loss can be
    /// among what it did not tell: the sessions end with it all the same.
    fn end_at_the_losses_told(&self, clients: &Clients, mut causes: FollowedReadings) {
        let (mut in_control, mut fell_behind) = (false, false);
        loop {
            while let Some(told) = causes.next_blocking() {
                let was_in_control = std::mem::replace(&mut in_control, number(&told.reading) == 0);
                // Another cause than before is no other loss.
                if fell_behind || (was_in_control && !in_control) {
                    self.end_with_control(Instant::now());
                }
                fell_behind = false;
            }
            if !causes.fell_behind() {
                return;
            }
            fell_behind = true;
            causes = control_losses(clients);
        }
    }

    pub fn all(&self, now: Instant) -> Vec<SessionShown> {
        let state = self.at(now);
        let shown = |(generation, session): (&u64, &Session)| SessionShown {
            id: session.id.clone(),
            generation: *generation,
            age: now.saturating_duration_since(session.last_seen),
            owns: state.owned_by(*generation),
        };
        state.sessions.iter().map(shown).collect()
    }

    pub fn closest_margin(&self) -> Option<Duration> {
        self.state.lock().expect("no holder panics").closest_margin
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_frontend::ClientLimits;
    use ethercat_port::{TargetId, TargetInfo, TargetKind, Value};
    use ethercat_testkit::played_cycle::{PlayedCycle, until};

    const VALVE: Place = (3, 5);

    fn sessions() -> Sessions {
        Sessions::new("this run".into())
    }

    fn opened(sessions: &Sessions, id: &str, now: Instant) -> Authority {
        let generation = sessions.open(id, now).unwrap().generation;
        Authority { id: id.into(), boot_id: sessions.boot_id().into(), generation }
    }

    #[test]
    fn a_session_that_owns_something_expires_after_its_lease_and_one_that_owns_nothing_much_later() {
        let (sessions, start) = (sessions(), Instant::now());
        let owner = opened(&sessions, "owner", start);
        let idle = opened(&sessions, "idle", start);
        sessions.credit(&owner, &[VALVE], 1, start).unwrap();

        let after = start + LEASE;
        assert_eq!(sessions.renew(&owner, after), Err(SessionRefusal::Unknown));
        assert!(sessions.renew(&idle, after).is_ok());
        assert_eq!(sessions.renew(&idle, after + IDLE_LEASE), Err(SessionRefusal::Unknown));
    }

    #[test]
    fn a_heartbeat_within_the_lease_keeps_the_session_and_what_it_owns() {
        let (sessions, start) = (sessions(), Instant::now());
        let owner = opened(&sessions, "owner", start);
        sessions.credit(&owner, &[VALVE], 1, start).unwrap();
        let margin = Duration::from_millis(1);
        let mut now = start;
        for _ in 0..3 {
            now += LEASE - margin;
            assert_eq!(sessions.renew(&owner, now).unwrap().owns, [VALVE]);
        }
        assert_eq!(sessions.closest_margin(), Some(margin));
    }

    #[test]
    fn a_place_belongs_to_the_session_that_gave_the_later_command_whichever_outcome_is_seen_first() {
        let (sessions, now) = (sessions(), Instant::now());
        let (first, second) = (opened(&sessions, "first", now), opened(&sessions, "second", now));
        assert_eq!(sessions.credit(&second, &[VALVE], 2, now).unwrap().owns, [VALVE]);
        assert_eq!(sessions.credit(&first, &[VALVE], 1, now).unwrap().owns, []);
        assert_eq!(sessions.renew(&second, now).unwrap().owns, [VALVE]);
        assert_eq!(sessions.credit(&first, &[VALVE], 3, now).unwrap().owns, [VALVE]);
        assert_eq!(sessions.renew(&second, now).unwrap().owns, []);
    }

    #[test]
    fn an_id_is_of_one_session_at_a_time_and_free_again_once_that_is_closed() {
        let (sessions, now) = (sessions(), Instant::now());
        let first = opened(&sessions, "client", now);
        assert_eq!(sessions.open("client", now), Err(SessionRefusal::IdNotUsable));
        sessions.close(&first, now).unwrap();
        assert!(sessions.open("client", now).unwrap().generation > first.generation);
    }

    #[test]
    fn closing_tells_what_the_session_owned_and_closing_again_changes_nothing() {
        let (sessions, now) = (sessions(), Instant::now());
        let owner = opened(&sessions, "owner", now);
        sessions.credit(&owner, &[VALVE], 1, now).unwrap();
        let closed = sessions.close(&owner, now).unwrap();
        assert_eq!(closed.owns, [VALVE]);
        let again = sessions.close(&owner, now).unwrap();
        assert_eq!((again.owns, again.revision), (vec![], closed.revision));
    }

    #[test]
    fn a_session_of_another_run_of_the_server_is_unknown_also_to_a_close() {
        let (sessions, now) = (sessions(), Instant::now());
        let elsewhere = Authority { boot_id: "another run".into(), ..opened(&sessions, "client", now) };
        assert_eq!(sessions.renew(&elsewhere, now), Err(SessionRefusal::Unknown));
        assert_eq!(sessions.credit(&elsewhere, &[VALVE], 1, now), Err(SessionRefusal::Unknown));
        assert_eq!(sessions.close(&elsewhere, now), Err(SessionRefusal::Unknown));
    }

    /// A machine with no more than its number for a loss of control, which it has not lost.
    fn in_control(limits: ClientLimits) -> (Clients, PlayedCycle) {
        let control_loss = TargetInfo::new(bus_target::CONTROL_LOSS, TargetKind::Integer);
        let (port, cycle) = PlayedCycle::new(vec![(control_loss, HELD)]);
        (ethercat_frontend::start(port, Vec::new(), limits).unwrap(), cycle)
    }

    /// A period with this cause, until the front end has it.
    fn control_is(cause: Value, cycle: &mut PlayedCycle, clients: &Clients) {
        cycle.period_with(&[(CONTROL_LOSS, cause)]);
        cycle.waits_for_the_reader(|| clients.readings(&[]).0);
    }

    const CONTROL_LOSS: TargetId = 0;
    const HELD: Value = Value::Integer(0);
    const LOST: Value = Value::Integer(4);
    const LOST_FOR_ANOTHER_CAUSE: Value = Value::Integer(3);

    #[test]
    fn a_session_opened_while_control_is_lost_outlives_another_cause_and_ends_with_the_next_loss() {
        let (clients, mut cycle) = in_control(ClientLimits::default());
        let (sessions, now) = (Arc::new(sessions()), Instant::now());
        sessions.end_at_each_control_loss(&clients);
        let left = |count: usize| until("only so many sessions are left", || sessions.all(now).len() == count);
        control_is(HELD, &mut cycle, &clients);
        opened(&sessions, "before", now);
        control_is(LOST, &mut cycle, &clients);
        left(0);
        opened(&sessions, "in-the-loss", now);
        control_is(LOST_FOR_ANOTHER_CAUSE, &mut cycle, &clients);
        control_is(HELD, &mut cycle, &clients);
        // Nothing tells when the last changes were taken.
        std::thread::sleep(Duration::from_millis(50));
        left(1);
        control_is(LOST, &mut cycle, &clients);
        left(0);
    }

    #[test]
    fn sessions_end_with_a_loss_among_changes_that_were_not_told_and_with_the_losses_after_it() {
        let (clients, mut cycle) = in_control(ClientLimits::default().unread(1));
        let (sessions, now) = (Arc::new(sessions()), Instant::now());
        let causes = control_losses(&clients);
        for cause in [HELD, LOST, HELD] {
            control_is(cause, &mut cycle, &clients);
        }
        opened(&sessions, "before", now);
        let (watching, told) = (sessions.clone(), clients.clone());
        std::thread::spawn(move || watching.end_at_the_losses_told(&told, causes));
        let none_left = || sessions.all(now).is_empty();
        until("the session has ended", || {
            cycle.period_with(&[]);
            none_left()
        });
        opened(&sessions, "after", now);
        control_is(LOST, &mut cycle, &clients);
        until("the session has ended", none_left);
    }

    #[test]
    fn a_session_beyond_the_most_there_can_be_is_refused() {
        let (sessions, now) = (sessions(), Instant::now());
        for number in 0..MOST_SESSIONS {
            opened(&sessions, &format!("client-{number}"), now);
        }
        assert_eq!(sessions.open("one-more", now), Err(SessionRefusal::TooMany));
    }
}
