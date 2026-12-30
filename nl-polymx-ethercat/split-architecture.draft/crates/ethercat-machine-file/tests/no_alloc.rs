//! Invariant check, not a behaviour test: a period on the cycle thread doesn't allocate. The
//! behaviour this protects, a period without latency spikes, can't be asserted reliably.

mod common;

use common::{KEEP_CLOSED, Rig, clamp};
use ethercat_realtime::{OUTPUTS_LET_GO_AFTER, WakeUp};
use ethercat_port::Value;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.with(Cell::get) {
            ALLOCATIONS.with(|count| count.set(count.get() + 1));
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn a_period_with_commands_functions_a_sequence_a_failed_exchange_and_a_loss_of_control_doesnt_allocate() {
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
        // The simulated bus's lock and recording aren't the cycle's; only the step is measured.
        rig.sim.set_failing(round % 10 == 5);
        // The server is late in the period after the failed one, with commands that wait.
        if round % 10 == 6 {
            rig.stall(OUTPUTS_LET_GO_AFTER);
        }
        COUNTING.with(|on| on.set(true));
        rig.cycle.step(WakeUp::ON_TIME);
        COUNTING.with(|on| on.set(false));
        rig.read();
    }
    assert_eq!(ALLOCATIONS.with(Cell::get), 0);
    assert!(
        rig.outcomes.len() > 100,
        "the measured periods did real work"
    );
    let losses = rig.state.as_ref().unwrap().bus.control_loss.unwrap().count;
    assert!(losses >= 5, "control was lost {losses} times");
    let blinked = rig.changes("Blinks").len();
    assert!(blinked > 10, "the sequence ran: {blinked} changes");
}
