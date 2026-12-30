//! Invariant check, not a behaviour test: a period on the cycle thread neither allocates nor
//! frees memory. The behaviour this protects, a period without latency spikes, can't be asserted
//! reliably.

mod common;

use common::{EL2008, KEEP_CLOSED, Rig, clamp};
use ethercat_realtime::{OUTPUTS_LET_GO_AFTER, SetUpStep, WakeUp};
use ethercat_port::Value;
use ethercat_port::bus_target::IN_CONTROL;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    /// Calls of the allocator, to allocate and to free.
    static CALLS: Cell<u64> = const { Cell::new(0) };
}

fn count_call() {
    if COUNTING.with(Cell::get) {
        CALLS.with(|count| count.set(count.get() + 1));
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count_call();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        count_call();
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// One step of the cycle alone. The simulated bus's lock and recording aren't the cycle's.
fn counted_step(rig: &mut Rig) {
    COUNTING.with(|on| on.set(true));
    rig.cycle.step(WakeUp::ON_TIME);
    COUNTING.with(|on| on.set(false));
}

#[test]
fn a_period_in_which_the_ring_is_looked_at_or_set_up_again_neither_allocates_nor_frees() {
    let mut rig = Rig::new(clamp());
    rig.steps(2);
    let set_ups = rig.sim.set_ups();
    rig.sim.lose_supply(EL2008);
    // Lost, back while the first set-ups fail, and set up again.
    for period in 0..10_000 {
        if period == 500 {
            rig.sim.return_supply(EL2008);
            rig.sim.fail_set_ups_at(Some(SetUpStep::Op));
        }
        if period == 5_000 {
            rig.sim.fail_set_ups_at(None);
        }
        rig.mailbox.serve_pending();
        rig.clock.pass(rig.port.description.period);
        counted_step(&mut rig);
        rig.read();
    }
    assert!(rig.sim.set_ups() > set_ups + 1, "a set-up failed and one succeeded");
    assert_eq!(rig.reading(IN_CONTROL).value, Value::Digital(true));
    assert_eq!(CALLS.with(Cell::get), 0);
}

#[test]
fn a_period_with_commands_functions_a_sequence_a_failed_exchange_and_a_loss_of_control_neither_allocates_nor_frees() {
    let mut config = clamp();
    let (closed, lamp) = (config.input("Closed"), config.output("Lamp"));
    let blink = config.virtual_signal("Blink", false).client_writable();
    let blinks = config.virtual_signal("Blinks", false).read_only();
    config.on_cycle("LampOff", move |io| {
        if io.read(closed) != Some(true) {
            io.set(lamp, false);
        }
        if io.period() % 13 == 0 {
            io.ask_for_start_state();
        }
    });
    config.on_command("Blink", move |io, command| {
        match command.target == blink.id() && io.read(blinks) {
            true => Err(ethercat_realtime::Refusal("blinking")),
            false => Ok(()),
        }
    });
    config.sequence("Blink", async move |io| {
        loop {
            io.until(|io| io.read(blink)).await;
            io.set(blinks, true);
            io.wait_cycles(3).await;
            io.set(blink, false);
            io.set(blinks, false);
        }
    });
    let mut rig = Rig::new(config);
    rig.steps(2);
    let lamp = rig.port.description.target("Lamp").unwrap();
    let close = rig.port.description.target("Close").unwrap();
    let guard = rig.port.description.target(KEEP_CLOSED).unwrap();
    let blink = rig.port.description.target("Blink").unwrap();

    let mut id = 0;
    for round in 0..50 {
        rig.set_input(1, 0, round % 7 != 3);
        for (target, value) in [
            (lamp, round % 2 == 0),
            (close, true),
            (guard, round % 2 == 0),
            (blink, true),
        ] {
            id += 1;
            rig.port
                .commands
                .submit(ethercat_port::Command {
                    id,
                    target,
                    value: Value::Digital(value),
                })
                .unwrap();
        }
        rig.sim.set_failing(round % 10 == 5);
        // The server is late in the period after the failed one, with commands that wait.
        if round % 10 == 6 {
            rig.stall(OUTPUTS_LET_GO_AFTER);
        }
        counted_step(&mut rig);
        rig.read();
    }
    assert_eq!(CALLS.with(Cell::get), 0);
    assert!(
        rig.outcomes.len() > 100,
        "the measured periods did real work"
    );
    let losses = rig.state.as_ref().unwrap().control_loss.unwrap().count;
    assert!(losses >= 5, "control was lost {losses} times");
    let blinked = rig.changes("Blinks").len();
    assert!(blinked > 10, "the sequence ran: {blinked} changes");
}
