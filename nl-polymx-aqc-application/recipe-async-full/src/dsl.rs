//! The engine's primitives as plain async functions: a step with a time budget, sending a
//! command (returning its result), waiting for signals, and checking signals once.
//! `parallel` is `tokio::try_join!`; `goto`, `on_failure` and `branch_on` are `match`, `if`
//! and `loop`; `post_actions` + `wait_for_post` are the next lines of the same step body.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::future::Future;
use std::rc::Rc;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::{Instant, timeout};

use crate::descriptions::{Descriptions, Language};
use crate::machine::{Command, Devices, Request, World};

#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    /// The step's name with its scopes, e.g. `scan_b/start_laser`.
    pub step: String,
    pub kind: FaultKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FaultKind {
    StepTimeout,
    CommandFailed { cmd: Command, reason: String },
    /// The module's reply did not carry the result the command returns.
    UnexpectedReply { cmd: Command },
    MissingSignal,
    StatusStreamClosed,
    /// A recipe check found the cell in a state it must not continue from.
    CheckFailed(&'static str),
}

pub struct Ctx<D> {
    devices: Rc<D>,
    world: watch::Receiver<World>,
    descriptions: Rc<Descriptions>,
    language: Language,
    steps_run: Rc<RefCell<BTreeSet<String>>>,
    started: Instant,
    scopes: Vec<&'static str>,
}

pub fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}

impl<D: Devices> Ctx<D> {
    pub fn new(devices: D, world: watch::Receiver<World>, descriptions: Descriptions, language: Language) -> Self {
        Self {
            devices: Rc::new(devices),
            world,
            descriptions: Rc::new(descriptions),
            language,
            steps_run: Rc::default(),
            started: Instant::now(),
            scopes: Vec::new(),
        }
    }

    /// Every step name, with its scopes, that has started so far.
    #[cfg(test)]
    pub fn steps_run(&self) -> BTreeSet<String> {
        self.steps_run.borrow().clone()
    }

    /// Runs `body` with a context whose steps are named inside `name`. The body's own `m`
    /// shadows the outer one, so a step in the block cannot escape the scope.
    pub async fn scope<T>(&self, name: &'static str, body: impl AsyncFnOnce(&Self) -> T) -> T {
        let mut scopes = self.scopes.clone();
        scopes.push(name);
        let scoped = Self {
            devices: Rc::clone(&self.devices),
            world: self.world.clone(),
            descriptions: Rc::clone(&self.descriptions),
            language: self.language,
            steps_run: Rc::clone(&self.steps_run),
            started: self.started,
            scopes,
        };
        body(&scoped).await
    }

    fn qualified(&self, step: &str) -> String {
        let mut path: Vec<&str> = self.scopes.clone();
        path.push(step);
        path.join("/")
    }

    /// Runs `body` as the step `name`; the budget covers the whole body, as `timeout_ms`
    /// does. Dropping the body on timeout cancels the waits, not the module's own work.
    pub async fn step<T>(
        &self,
        name: &str,
        budget: Duration,
        body: impl Future<Output = Result<T, FaultKind>>,
    ) -> Result<T, Fault> {
        let step = self.begin(name);
        let outcome = match timeout(budget, body).await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(kind)) => Err(kind),
            Err(_) => Err(FaultKind::StepTimeout),
        };
        self.log(&step, if outcome.is_ok() { "done" } else { "FAULT" });
        outcome.map_err(|kind| Fault { step, kind })
    }

    /// `step` whose fault the recipe goes on without; the step log still shows it.
    pub async fn step_allowed_to_fail<T>(
        &self,
        name: &str,
        budget: Duration,
        body: impl Future<Output = Result<T, FaultKind>>,
    ) -> Option<T> {
        self.step(name, budget, body).await.ok()
    }

    /// `branch_on`: evaluates `condition` once, without waiting; a module without status faults.
    pub fn check(&self, name: &str, condition: impl FnOnce(&World) -> Option<bool>) -> Result<bool, Fault> {
        let step = self.begin(name);
        // Bound first: a borrow in the match head would hold the status lock.
        let value = condition(&self.world.borrow());
        match value {
            Some(value) => {
                self.log(&step, if value { "true" } else { "false" });
                Ok(value)
            }
            None => {
                self.log(&step, "FAULT");
                Err(Fault { step, kind: FaultKind::MissingSignal })
            }
        }
    }

    /// A check whose false outcome faults the recipe with `failure`.
    pub fn fault_unless(
        &self,
        name: &str,
        condition: impl FnOnce(&World) -> Option<bool>,
        failure: &'static str,
    ) -> Result<(), Fault> {
        match self.check(name, condition)? {
            true => Ok(()),
            false => Err(Fault { step: self.qualified(name), kind: FaultKind::CheckFailed(failure) }),
        }
    }

    /// Sends `request` and returns the result of the module's reply.
    pub async fn send<R: Request>(&self, request: R) -> Result<R::Output, FaultKind> {
        let cmd = request.into_command();
        let reply = self
            .devices
            .send(cmd.clone())
            .await
            .map_err(|reason| FaultKind::CommandFailed { cmd: cmd.clone(), reason })?;
        R::output(reply).ok_or(FaultKind::UnexpectedReply { cmd })
    }

    /// `send`, then waits until `condition` holds, as a step's `actions` + `wait_for`.
    pub async fn send_until<R: Request>(
        &self,
        request: R,
        condition: impl Fn(&World) -> Option<bool>,
    ) -> Result<R::Output, FaultKind> {
        let output = self.send(request).await?;
        self.wait_for(condition).await?;
        Ok(output)
    }

    /// Waits until `predicate` holds; a module that has not reported yet counts as "not yet".
    pub async fn wait_for(&self, predicate: impl Fn(&World) -> Option<bool>) -> Result<(), FaultKind> {
        let mut world = self.world.clone();
        world
            .wait_for(|w| predicate(w) == Some(true))
            .await
            .map(|_| ())
            .map_err(|_| FaultKind::StatusStreamClosed)
    }

    /// Records and logs the start of `name` with its description; returns its scoped name.
    fn begin(&self, name: &str) -> String {
        let step = self.qualified(name);
        self.steps_run.borrow_mut().insert(step.clone());
        let description = self.descriptions.get(&step, self.language).unwrap_or("(no description)");
        self.log(&step, &format!("start  {description}"));
        step
    }

    fn log(&self, step: &str, event: &str) {
        let t = self.started.elapsed().as_secs_f64();
        println!("{t:8.1}s  {step:<40} {event}");
    }
}
