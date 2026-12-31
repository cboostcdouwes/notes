//! The pump thread: the port's one reader. It never waits for a client or for the queue.

use crate::client::{Answer, CYCLE_DISPLAY_GROUP, ClientLimits, Clients, DescribedMachine, NotGiven, Told};
use crate::command_log::AlikeCalls;
use crate::log_allowance::LogAllowances;
use crate::targets::FrontTarget;
use ethercat_port::{
    Command, CommandId, Commands, Description, Event, Mailbox, Outcome, Port, Reading, Reason,
    State, TargetId, TargetInfo, Updates, Value, bus_target,
};
use std::collections::BTreeMap;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{Notify, mpsc, oneshot};

/// The place of an abstraction among the front end's own targets, and what a command gives it.
pub(crate) type ToAbstraction = (usize, Value);

/// The id of a call whose commands are in the queue, and the way its answer comes.
pub(crate) type InTheQueue = (CommandId, oneshot::Receiver<Answer>);

/// A call whose commands are in the queue.
struct Call {
    /// The machine's commands it became, each with its target and, once known, its outcome.
    parts: Vec<(TargetId, Option<Outcome>)>,
    /// The abstraction the command was for and what it was given, if it was for one.
    front: Option<ToAbstraction>,
    answer: oneshot::Sender<Answer>,
}

/// The port's one way in, and the calls whose answer is still to come.
struct Sending {
    /// `None` once the pump has ended: a command given after that would be carried out without
    /// anyone hearing of it.
    commands: Option<Commands>,
    last_id: CommandId,
    /// By the id of each call, which its first command has too; its others have the ids after it.
    unanswered: BTreeMap<CommandId, Call>,
}

impl Sending {
    /// Notes the outcome of a command, and gives the call it is of once it was the last.
    fn settle(&mut self, id: CommandId, outcome: Outcome) -> Option<Call> {
        let (&first, call) = self.unanswered.range_mut(..=id).next_back()?;
        // No call has a place for the pump's own commands: their outcomes go to nobody.
        call.parts.get_mut(usize::try_from(id - first).ok()?)?.1 = Some(outcome);
        if call.parts.iter().any(|(_, outcome)| outcome.is_none()) {
            return None;
        }
        self.unanswered.remove(&first)
    }
}

pub(crate) struct Shared {
    /// The machine's targets, then the front end's own.
    pub(crate) description: Arc<Description>,
    /// The machine's targets alone, as the port describes them.
    machine: Arc<Description>,
    /// Taken by threads above the port only, and never while an abstraction's code runs.
    sending: Mutex<Sending>,
    /// The most commands the queue holds.
    pub(crate) capacity: usize,
    /// The latest published state.
    state: Mutex<Arc<State>>,
    targets: Vec<Box<dyn FrontTarget>>,
    pub(crate) mailbox: Mailbox,
    pub(crate) limits: ClientLimits,
    pub(crate) log_allowances: Arc<LogAllowances<AlikeCalls>>,
    /// Told at every published state, when the cycle has emptied the command queue, and when
    /// the pump ends.
    pub(crate) room: Notify,
}

impl Shared {
    pub(crate) fn state(&self) -> Arc<State> {
        self.state.lock().expect("no holder panics").clone()
    }

    fn sending(&self) -> MutexGuard<'_, Sending> {
        self.sending.lock().expect("no holder panics")
    }

    fn of_the_machine(&self, target: TargetId) -> bool {
        usize::from(target) < self.machine.targets.len()
    }

    fn front(&self, target: TargetId) -> Option<usize> {
        let index = usize::from(target).checked_sub(self.machine.targets.len())?;
        (index < self.targets.len()).then_some(index)
    }

    pub(crate) fn reading(&self, target: TargetId, readings: &[Reading]) -> Option<Reading> {
        match self.front(target) {
            Some(front) => Some(self.targets[front].reading(readings)),
            None => readings.get(usize::from(target)).copied(),
        }
    }

    /// The machine's commands for the commands of a call, and the abstraction it was for with
    /// what it was given.
    pub(crate) fn parts(
        &self,
        commands: &[(TargetId, Value)],
    ) -> Result<(Vec<(TargetId, Value)>, Option<ToAbstraction>), NotGiven> {
        let rejected = |reason, command| NotGiven::Rejected { reason, command };
        if let [(target, value)] = *commands
            && let Some(front) = self.front(target)
        {
            let parts = self.targets[front].commands(value, &self.state().readings, &self.machine);
            let parts = parts.map_err(|reason| rejected(reason, 0))?;
            return match parts.iter().all(|(part, _)| self.of_the_machine(*part)) {
                true => Ok((parts, Some((front, value)))),
                false => Err(rejected(Reason::UnknownTarget, 0)),
            };
        }
        match commands.iter().position(|(target, _)| !self.of_the_machine(*target)) {
            Some(command) => Err(rejected(Reason::UnknownTarget, command)),
            None => Ok((commands.to_vec(), None)),
        }
    }

    /// Puts the commands in the queue as one, if it has room for all.
    pub(crate) fn try_submit(
        &self,
        parts: &[(TargetId, Value)],
        front: Option<ToAbstraction>,
    ) -> Result<Option<InTheQueue>, NotGiven> {
        let mut sending = self.sending();
        let id = sending.last_id + 1;
        let commands = (id..).zip(parts).map(|(id, &(target, value))| Command { id, target, value });
        let commands: Vec<Command> = commands.collect();
        if sending.commands.as_mut().ok_or(NotGiven::Ended)?.submit_all(&commands).is_err() {
            return Ok(None);
        }
        let (tell, answer) = oneshot::channel();
        sending.last_id = commands.last().map_or(id, |last| last.id);
        if commands.is_empty() {
            // A command that became no commands is applied.
            let _ = tell.send(Answer { outcome: Outcome::Applied, period: self.state().period, rejected_command: None });
        } else {
            // In time: the pump looks for the call of an outcome behind this lock too.
            let parts = parts.iter().map(|(target, _)| (*target, None)).collect();
            sending.unanswered.insert(id, Call { parts, front, answer: tell });
        }
        Ok(Some((id, answer)))
    }
}

/// Why the front end did not start.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StartError {
    /// What the abstractions say they are made of does not fit the machine's targets.
    #[error("the abstractions do not fit the machine: {}", .0.join("; "))]
    MadeOf(Vec<String>),
    /// Abstractions that have the name of another target.
    #[error("the names are taken already: {}", .0.join(", "))]
    NameTaken(Vec<String>),
    #[error("the pump thread did not start: {0}")]
    Thread(#[from] io::Error),
}

/// The description clients get: the machine's targets, then the abstractions, with every
/// target an abstraction is made of described as a part of it.
fn with_abstractions(machine: &Description, targets: &[Box<dyn FrontTarget>]) -> Result<Description, StartError> {
    let mut described = machine.clone();
    let mut taken = Vec::new();
    for info in targets.iter().map(|target| target.info(machine)) {
        if described.target(&info.name).is_some() {
            taken.push(info.name.clone());
        }
        described.targets.push(info);
    }
    let mut problems = Vec::new();
    for (index, target) in targets.iter().enumerate() {
        let whole = machine.targets.len() + index;
        let name = described.targets[whole].name.clone();
        for part in target.made_of() {
            let already_of = match described.targets.get(usize::from(part)) {
                None => {
                    problems.push(format!("{name} is made of a target the machine lacks"));
                    continue;
                }
                Some(_) if usize::from(part) == whole => {
                    problems.push(format!("{name} is made of itself"));
                    continue;
                }
                Some(of) => of.part_of.map(|other| described.targets[usize::from(other)].name.clone()),
            };
            let of = &mut described.targets[usize::from(part)];
            match already_of {
                Some(other) => {
                    problems.push(format!("{name} is made of {}, which is a part of {other}", of.name));
                }
                None => of.part_of = Some(whole as TargetId),
            }
        }
    }
    match (problems.is_empty(), taken.is_empty()) {
        (false, _) => Err(StartError::MadeOf(problems)),
        (true, false) => Err(StartError::NameTaken(taken)),
        (true, true) => Ok(described),
    }
}

/// The machine as clients are told of it: `machine`'s targets followed by the abstractions
/// `targets`, and the groups the machine and the abstractions state for themselves. It takes a
/// description alone, so it also serves where no machine runs.
pub fn described(
    machine: &Description,
    targets: &[Box<dyn FrontTarget>],
) -> Result<DescribedMachine, StartError> {
    let description = Arc::new(with_abstractions(machine, targets)?);
    let of_the_cycle = |target: &TargetInfo| {
        let own = bus_target::ALL.contains(&target.name.as_str());
        (own || target.not_answering_device().is_some()).then(|| CYCLE_DISPLAY_GROUP.to_owned())
    };
    let of_its_block = |target: &TargetInfo| machine.function_block_of(target).map(|block| block.name.clone());
    let of_the_machine = |target: &TargetInfo| of_the_cycle(target).or_else(|| of_its_block(target));
    let display_groups = (machine.targets.iter().map(of_the_machine))
        .chain(targets.iter().map(|target| target.display_group()))
        .collect();
    Ok(DescribedMachine { description, display_groups, device_display_groups: Arc::new([]) })
}

/// Starts the pump thread, which runs until the realtime part ends: the front end has no stop
/// of its own, and its clients' calls and follows end when the pump does. `targets` are the
/// machine's abstractions; they follow the machine's own targets in the description clients
/// get, which shows what each is made of as its parts.
pub fn start(
    port: Port,
    targets: Vec<Box<dyn FrontTarget>>,
    limits: ClientLimits,
) -> Result<Clients, StartError> {
    let Port { description, commands, updates, mailbox } = port;
    let described = described(&description, &targets)?;
    let shared = Arc::new(Shared {
        description: described.description().clone(),
        machine: description,
        capacity: commands.capacity(),
        sending: Mutex::new(Sending { commands: Some(commands), last_id: 0, unanswered: BTreeMap::new() }),
        // Before the first published state: the one the cycle started with.
        state: Mutex::new(Arc::new(updates.last().clone())),
        targets,
        mailbox,
        limits,
        log_allowances: Arc::default(),
        room: Notify::new(),
    });
    let (requests, requested) = std::sync::mpsc::channel();
    let clients = Clients { shared: shared.clone(), requests, described };
    let pump = Pump {
        shared,
        requested,
        followers: Vec::new(),
        to_send: Vec::new(),
        dropped_changes: DroppedChanges::default(),
    };
    std::thread::Builder::new().name("pump".into()).spawn(move || pump.run(updates))?;
    Ok(clients)
}

/// How long at least lies between two lines in the log about dropped changes.
const DROPPED_CHANGES_TOLD_EVERY: Duration = Duration::from_secs(1);

/// The changes the port dropped because the pump fell behind, and that no line in the log has
/// told of yet. The followers need nothing for them: they are told what differs from what they
/// were told last at every update. Lost for good is a change and its return in between.
#[derive(Default)]
struct DroppedChanges {
    untold: u64,
    told_at: Option<Instant>,
}

impl DroppedChanges {
    /// Counts what the port dropped since the last update, and gives how many to tell of now:
    /// all that are untold, once [`DROPPED_CHANGES_TOLD_EVERY`] has passed since the last line.
    fn to_tell(&mut self, dropped: u64, now: Instant) -> Option<u64> {
        self.untold += dropped;
        let due = self.told_at.is_none_or(|told_at| now.duration_since(told_at) >= DROPPED_CHANGES_TOLD_EVERY);
        if self.untold == 0 || !due {
            return None;
        }
        self.told_at = Some(now);
        Some(std::mem::take(&mut self.untold))
    }
}

/// The way a client's readings go to it.
pub(crate) struct Mail {
    pub(crate) readings: mpsc::Sender<Told>,
    /// Set before its readings end because it left too many unread.
    pub(crate) fell_behind: Arc<AtomicBool>,
}

impl Mail {
    /// Whether the client still reads: one whose mail is full has stopped, and one whose mail
    /// is closed has left.
    fn send(&self, told: Told) -> bool {
        let sent = self.readings.try_send(told);
        if let Err(TrySendError::Full(_)) = sent {
            self.fell_behind.store(true, Ordering::Relaxed);
        }
        sent.is_ok()
    }
}

/// What a client asks the pump: to be told the readings of these targets.
pub(crate) struct FollowRequest {
    pub(crate) targets: Vec<TargetId>,
    /// The fewest periods between two readings of a target; 0 and 1 are every change.
    pub(crate) apart: u64,
    pub(crate) mail: Mail,
}

/// A client's follow of its targets.
struct Follower {
    mail: Mail,
    apart: u64,
    /// The period of the first readings it was told, which hold every change up to it.
    from: u64,
    /// Per target what it was told last, in the description's order.
    last: Vec<Told>,
}

/// Whether two readings tell a follower something different: another value, or one that is
/// known where the other was not.
fn differs(reading: Reading, told: Reading) -> bool {
    reading.value != told.value || reading.fresh_at.is_some() != told.fresh_at.is_some()
}

fn every_change(apart: u64) -> bool {
    apart <= 1
}

impl Follower {
    /// Tells the reading of each target it starts from. Whether the client still reads.
    fn start(&mut self, shared: &Shared, targets: Vec<TargetId>, from: &State) -> bool {
        for target in targets {
            let Some(reading) = shared.reading(target, &from.readings) else { continue };
            let told = Told { target, reading, period: from.period };
            if !self.mail.send(told) {
                return false;
            }
            self.last.push(told);
        }
        self.last.sort_by_key(|last| last.target);
        self.last.dedup_by_key(|last| last.target);
        true
    }

    /// Tells `now` where it differs from what was told last. Whether the client still reads.
    fn tell(mail: &Mail, last: &mut Told, now: Told) -> bool {
        if !differs(now.reading, last.reading) {
            return true;
        }
        *last = now;
        mail.send(now)
    }

    /// Tells a change the port reported where the client follows every change, also one that a
    /// later change in the same state has undone. Whether the client still reads.
    fn changed(&mut self, change: Told) -> bool {
        if !every_change(self.apart) || change.period <= self.from {
            return true;
        }
        match self.last.binary_search_by_key(&change.target, |last| last.target) {
            Ok(at) => Follower::tell(&self.mail, &mut self.last[at], change),
            Err(_) => true,
        }
    }

    /// Tells what differs from what was told last, and is due: a value the port reports no
    /// changes of, such as a position; what the time between two readings held back; an
    /// abstraction's reading; and what was lost below the port. Whether the client still reads.
    fn published(&mut self, shared: &Shared, state: &State) -> bool {
        if self.mail.readings.is_closed() {
            return false;
        }
        for last in &mut self.last {
            if state.period < last.period.saturating_add(self.apart.max(1)) {
                continue;
            }
            let Some(reading) = shared.reading(last.target, &state.readings) else { continue };
            let now = Told { target: last.target, reading, period: state.period };
            if !Follower::tell(&self.mail, last, now) {
                return false;
            }
        }
        true
    }
}

/// It holds the mail of every client whenever an abstraction's code runs, so that a mistake
/// there ends no client's readings before commands are refused.
struct Pump {
    shared: Arc<Shared>,
    requested: Receiver<FollowRequest>,
    followers: Vec<Follower>,
    /// Commands of the pump's own that found no room yet; sent first at its next wake.
    to_send: Vec<(TargetId, Value)>,
    dropped_changes: DroppedChanges,
}

impl Drop for Pump {
    /// Refuses every command from now on, also when the thread ends on a mistake in its code or
    /// an abstraction's, and only then ends what the clients wait for.
    fn drop(&mut self) {
        let mut sending = self.shared.sending();
        sending.commands = None;
        sending.unanswered.clear();
        drop(sending);
        self.shared.room.notify_waiters();
    }
}

impl Pump {
    fn run(mut self, mut updates: Updates) {
        while let Some(update) = updates.wait() {
            let state = Arc::new(update.state.clone());
            let before = std::mem::replace(&mut *self.shared.state.lock().expect("no holder panics"), state.clone());
            let (now, readings) = (state.period, &state.readings);
            if let Some(dropped) = self.dropped_changes.to_tell(update.events_lost, Instant::now()) {
                tracing::warn!(
                    "the front end fell behind the cycle: {dropped} changes were dropped before it \
                     read them, up to period {now}"
                );
            }
            // Read after the update was taken and before its events: who asked to follow before
            // one of these changes came is told it.
            while let Ok(request) = self.requested.try_recv() {
                self.follow(request, &before, &state);
            }
            for event in update.events {
                match event {
                    Event::Outcome { id, outcome, period, .. } => self.outcome(id, outcome, period),
                    Event::Changed { target, value, period, .. } => {
                        // No fresher than the period it came in, also where it is told later.
                        let fresh_at = readings[usize::from(target)].fresh_at.map(|fresh_at| fresh_at.min(period));
                        let change = Told { target, reading: Reading { value, fresh_at }, period };
                        self.followers.retain_mut(|follower| follower.changed(change));
                    }
                    _ => {}
                }
            }
            self.followers.retain_mut(|follower| follower.published(&self.shared, &state));
            self.send_own();
            // The cycle took what was queued before it published this state.
            self.shared.room.notify_waiters();
        }
    }

    /// Starts a follow. The changes that came with the state `present` have not been told yet,
    /// and were made after the state `before`.
    fn follow(&mut self, request: FollowRequest, before: &State, present: &State) {
        let FollowRequest { targets, apart, mail } = request;
        // Who follows every change is told those that came with this state after this, so it
        // starts from the readings before them, where any were published.
        let from = match every_change(apart) && before.period > 0 {
            true => before,
            false => present,
        };
        let follower = self.followers.push_mut(Follower { mail, apart, from: from.period, last: Vec::new() });
        if !follower.start(&self.shared, targets, from) {
            self.followers.pop();
        }
    }

    fn outcome(&mut self, id: CommandId, outcome: Outcome, period: u64) {
        let Some(call) = self.shared.sending().settle(id, outcome) else { return };
        let outcomes = call.parts.into_iter().filter_map(|(target, outcome)| Some((target, outcome?)));
        let outcomes: Vec<(TargetId, Outcome)> = outcomes.collect();
        let rejected = outcomes.iter().position(|(_, outcome)| *outcome != Outcome::Applied);
        // What an abstraction's command became is all at the place of that one command.
        let place = |part| if call.front.is_some() { 0 } else { part };
        // Nobody reads it where the client has left.
        let _ = call.answer.send(Answer {
            outcome: rejected.map_or(Outcome::Applied, |part| outcomes[part].1),
            period,
            rejected_command: rejected.map(place),
        });
        if let (Some((front, value)), Some(_)) = (call.front, rejected) {
            self.to_send.extend(self.shared.targets[front].after_a_rejection(value, &outcomes));
        }
    }

    /// Sends the pump's own commands where the queue has room for them; never waits. Their
    /// outcomes go to nobody.
    fn send_own(&mut self) {
        if self.to_send.is_empty() {
            return;
        }
        let mut sending = self.shared.sending();
        let Sending { commands: Some(commands), last_id, .. } = &mut *sending else { return };
        // One by one, not as a group: each is to be taken whatever becomes of the others.
        let mut sent = 0;
        for &(target, value) in &self.to_send {
            let id = *last_id + 1;
            if commands.submit(Command { id, target, value }).is_err() {
                break;
            }
            *last_id = id;
            sent += 1;
        }
        self.to_send.drain(..sent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_changes_are_told_of_at_once_and_then_together_once_the_time_between_lines_has_passed() {
        let mut dropped = DroppedChanges::default();
        let start = Instant::now();
        assert_eq!(dropped.to_tell(0, start), None);
        assert_eq!(dropped.to_tell(3, start), Some(3));
        let soon = start + DROPPED_CHANGES_TOLD_EVERY / 2;
        assert_eq!(dropped.to_tell(2, soon), None);
        assert_eq!(dropped.to_tell(5, soon), None);
        // Also in an update that dropped none itself.
        assert_eq!(dropped.to_tell(0, start + DROPPED_CHANGES_TOLD_EVERY), Some(7));
        assert_eq!(dropped.to_tell(0, start + 3 * DROPPED_CHANGES_TOLD_EVERY), None);
    }
}
