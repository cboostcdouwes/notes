//! Sequences: a cycle function written as one `async` function, which waits for a later period
//! where a plain cycle function would count periods itself. To the cycle a sequence is a cycle
//! function like any other.

use super::io::Io;
use crate::start::config::{Config, CycleFunction};
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

impl Config {
    /// Runs `start`'s future as a cycle function: in every period, at its place among the
    /// functions added with [`on_cycle`](Self::on_cycle), from where it waited to its next wait.
    /// Once the future ends nothing is run for it any more.
    pub fn sequence<F, S>(&mut self, name: &str, start: F)
    where
        F: FnOnce(SequenceIo) -> S + Send + 'static,
        S: Future<Output = ()> + 'static,
    {
        let start = move |io| {
            let mut running: Option<Pin<Box<dyn Future<Output = ()>>>> =
                Some(Box::pin(start(SequenceIo(io))));
            let advance: CycleFunction = Box::new(move |_| {
                let mut context = Context::from_waker(Waker::noop());
                if let Some(sequence) = &mut running
                    && sequence.as_mut().poll(&mut context).is_ready()
                {
                    running = None;
                }
            });
            advance
        };
        self.cycle_function(name, Box::new(start));
    }
}

/// A sequence's own [`Io`], which it keeps across periods, with the means to wait for a later
/// one.
pub struct SequenceIo(Io);

impl std::ops::Deref for SequenceIo {
    type Target = Io;
    fn deref(&self) -> &Io {
        &self.0
    }
}

impl SequenceIo {
    /// Returns in the next period.
    pub fn next_cycle(&self) -> NextCycle {
        NextCycle { waited: false }
    }

    /// Returns `count` periods later.
    pub async fn wait_cycles(&self, count: u32) {
        for _ in 0..count {
            self.next_cycle().await;
        }
    }

    /// Returns in the first period in which `condition` holds, this one included.
    pub async fn until(&self, condition: impl Fn(&Io) -> bool) {
        while !condition(&self.0) {
            self.next_cycle().await;
        }
    }
}

/// Suspends a sequence until the cycle polls it again.
pub struct NextCycle {
    waited: bool,
}

impl Future for NextCycle {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<()> {
        if self.waited {
            Poll::Ready(())
        } else {
            self.waited = true;
            Poll::Pending
        }
    }
}
