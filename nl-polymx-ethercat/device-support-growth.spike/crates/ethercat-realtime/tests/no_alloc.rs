//! Invariant check, not a behaviour test: a period on the cycle thread doesn't allocate. The
//! behaviour this protects, a period without latency spikes, can't be asserted reliably.

mod common;

use common::{CLAMP, Rig};
use ethercat_port::Value;
use ethercat_realtime::RuleKinds;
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
fn a_period_with_commands_rules_conditions_and_a_failed_exchange_doesnt_allocate() {
    let mut rig = Rig::new(CLAMP, &RuleKinds::builtin());
    rig.steps(2);
    let lamp = rig.port.description.target("Lamp").unwrap();
    let close = rig.port.description.target("Close").unwrap();
    let guard = rig.port.description.target("KeepClosed").unwrap();
    rig.set_input(1, 0, true);

    let mut id = 0;
    for round in 0..50 {
        for (target, value) in [
            (lamp, round % 2 == 0),
            (close, true),
            (guard, round % 2 == 0),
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
        COUNTING.with(|on| on.set(true));
        rig.cycle.step(0);
        COUNTING.with(|on| on.set(false));
        rig.read();
    }
    assert_eq!(ALLOCATIONS.with(Cell::get), 0);
    assert!(
        rig.outcomes.len() > 100,
        "the measured periods did real work"
    );
}
