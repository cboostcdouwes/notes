//! Can a function block be an `async` function that waits for cycles? The cycle polls the
//! function's future once per period with a waker that does nothing; `next_cycle` is the only
//! thing that suspends it. No runtime, and nothing is allocated after the start.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

/// What a sequence reads and sets. The values of one cycle; the cycle fills in the readings
/// before it polls and takes the outputs after.
#[derive(Default)]
pub struct Values {
    pub distance_mm: Option<f32>,
    pub eject: bool,
    pub valve: bool,
}

/// The sequence's own handle. It owns a reference to the values, so the future can keep it
/// across cycles; no borrow is held across an `await`.
#[derive(Clone)]
pub struct Io(Rc<RefCell<Values>>);

impl Io {
    pub fn distance_mm(&self) -> Option<f32> {
        self.0.borrow().distance_mm
    }

    pub fn eject(&self) -> bool {
        self.0.borrow().eject
    }

    pub fn set_valve(&self, open: bool) {
        self.0.borrow_mut().valve = open;
    }

    /// Suspends until the next cycle.
    pub fn next_cycle(&self) -> NextCycle {
        NextCycle { waited: false }
    }

    pub async fn wait_cycles(&self, count: u32) {
        for _ in 0..count {
            self.next_cycle().await;
        }
    }

    /// Returns in the first cycle in which `condition` holds, this one included.
    pub async fn until(&self, condition: impl Fn(&Io) -> bool) {
        while !condition(self) {
            self.next_cycle().await;
        }
    }
}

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

/// The cycle's side: holds the future, made once at the start on the cycle thread.
pub struct Sequence {
    values: Rc<RefCell<Values>>,
    future: Pin<Box<dyn Future<Output = ()>>>,
}

impl Sequence {
    /// `start` may come from another thread; the future it makes stays on this one.
    pub fn new<F>(start: impl FnOnce(Io) -> F + Send) -> Sequence
    where
        F: Future<Output = ()> + 'static,
    {
        let values = Rc::new(RefCell::new(Values::default()));
        Sequence {
            future: Box::pin(start(Io(values.clone()))),
            values,
        }
    }

    /// One cycle: readings in, the function runs to its next wait, the valve's level out.
    pub fn cycle(&mut self, distance_mm: Option<f32>, eject: bool) -> bool {
        {
            let mut values = self.values.borrow_mut();
            values.distance_mm = distance_mm;
            values.eject = eject;
        }
        let _ = self
            .future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()));
        self.values.borrow().valve
    }
}

pub const NEAR_MM: f32 = 50.0;
pub const DELAY: u32 = 5;
pub const BLAST: u32 = 3;

/// The sorter's ejector as a sequence.
pub async fn ejector(io: Io) {
    loop {
        // An item in front of the sensor, then gone. A reading that is not known is neither.
        io.until(|io| io.distance_mm().is_some_and(|mm| mm < NEAR_MM))
            .await;
        io.until(|io| io.distance_mm().is_some_and(|mm| mm >= NEAR_MM))
            .await;
        if !io.eject() {
            continue;
        }
        io.wait_cycles(DELAY).await;
        io.set_valve(true);
        io.wait_cycles(BLAST).await;
        io.set_valve(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAR: Option<f32> = Some(200.0);
    const NEAR: Option<f32> = Some(20.0);

    /// The valve's level in each cycle of `readings`.
    fn run(readings: &[(Option<f32>, bool)]) -> Vec<bool> {
        let mut sequence = Sequence::new(ejector);
        readings
            .iter()
            .map(|(distance, eject)| sequence.cycle(*distance, *eject))
            .collect()
    }

    fn passing_item(eject: bool) -> Vec<(Option<f32>, bool)> {
        let mut readings = vec![(FAR, eject), (NEAR, eject), (NEAR, eject)];
        readings.extend(std::iter::repeat_n((FAR, eject), 12));
        readings
    }

    #[test]
    fn the_valve_opens_delay_cycles_after_the_item_passed_and_stays_open_for_blast_cycles() {
        let valve = run(&passing_item(true));
        let passed_at = 3;
        let open: Vec<usize> = (0..valve.len()).filter(|&cycle| valve[cycle]).collect();
        let expected: Vec<usize> =
            (passed_at + DELAY as usize..passed_at + (DELAY + BLAST) as usize).collect();
        assert_eq!(open, expected);
    }

    #[test]
    fn an_item_passing_without_a_request_is_not_ejected() {
        assert!(run(&passing_item(false)).iter().all(|open| !open));
    }

    #[test]
    fn a_reading_that_is_not_known_does_not_count_as_the_item_having_passed() {
        let mut readings = vec![(FAR, true), (NEAR, true)];
        readings.extend(std::iter::repeat_n((None, true), 12));
        assert!(run(&readings).iter().all(|open| !open));
    }

    #[test]
    fn the_sequence_starts_again_for_the_next_item() {
        let mut readings = passing_item(true);
        readings.extend(passing_item(true));
        let opened = run(&readings)
            .windows(2)
            .filter(|pair| !pair[0] && pair[1])
            .count();
        assert_eq!(opened, 2);
    }
}
