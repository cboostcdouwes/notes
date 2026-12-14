//! Puts the second draft through the same use as the first: the same fake ring, the same five
//! device shapes, plus a rule. What the test has to supply itself is what the blind core leaves out.
mod common;
use common::*;
use seam_draft::blind_core::*;
use seam_draft::devices::terminal::PROFILES;
use seam_draft::parts;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The machine: which parts, in which order, and which points the client side may write.
/// The order is the call order within each phase.
fn machine(client: Vec<&'static str>) -> Vec<Box<dyn Part>> {
    vec![
        Box::new(parts::ClientPoints(client)),
        Box::new(parts::AnalogOut::new(0, &PROFILES[2], "Valve")),
        Box::new(parts::SingleAxis::new(1, "Sled")),
        Box::new(parts::DualAxis::new(2, ["LiftLeft", "LiftRight"])),
        Box::new(parts::SafetyPlc::new(3, vec!["Start", "Stop"], vec!["EStop", "Door"])),
        Box::new(parts::IoLinkMaster::new(4, vec![(0, "SledDistance"), (2, "LiftDistance")])),
        Box::new(parts::InhibitUnlessRunning::new("Door", "Sled", 3)),
    ]
}

fn client_points() -> Vec<&'static str> {
    vec![
        "Valve.set", "Sled.goal", "Sled.velocity", "Sled.start",
        "LiftLeft.goal", "LiftLeft.velocity", "LiftLeft.start", "LiftLeft.enable", "LiftLeft.inhibit",
        "LiftRight.goal", "LiftRight.velocity", "LiftRight.start", "LiftRight.enable", "LiftRight.inhibit",
    ]
}

#[test]
fn the_five_device_shapes_and_a_rule_run_as_parts_of_a_core_that_knows_none_of_them() {
    let mut ring = ring();
    let mut core = build(machine(client_points()), &mut ring).unwrap();
    assert!(ring.0[0].writes.contains(&(0x8000, 0x05)), "terminal startup SDO");
    assert_eq!(ring.0[1].registers, [0x0806], "register write before SAFE-OP");
    assert!(ring.0[4].writes.contains(&(0x8020, 0x28)), "port setting written after OP");

    let point = |core: &Blind, name: &str| core.point(name).unwrap();
    // A command with arguments is its argument points and a start counter.
    for (name, value) in [("Sled.goal", 50), ("Sled.velocity", 10), ("Sled.start", 1), ("LiftLeft.enable", 1), ("LiftLeft.goal", 7), ("LiftLeft.start", 1), ("LiftRight.goal", 9), ("LiftRight.start", 1)] {
        let target = point(&core, name);
        core.write(target, value);
    }
    core.step(&mut ring);
    assert_eq!(core.cell(point(&core, "LiftRight.refused")).value, 1, "a refusal is one more point");

    let before = ALLOCATIONS.load(Ordering::Relaxed);
    for _ in 0..1000 {
        core.step(&mut ring);
    }
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed), before, "a period allocates");

    assert_eq!(core.cell(point(&core, "Sled.position")).value, 50);
    assert_eq!(core.cell(point(&core, "LiftLeft.position")).value, 7);
    assert_eq!(core.cell(point(&core, "LiftRight.position")).value, 0);
    assert_eq!(core.cell(point(&core, "Stop")).value, 1);
    assert_eq!(core.cell(point(&core, "Door.state")).value, 3);
    assert_eq!(core.cell(point(&core, "LiftDistance.mm")).value, 88);

    ring.0[4].plugged = false;
    core.step(&mut ring);
    assert!(core.cell(point(&core, "SledDistance.mm")).fresh_at < core.period());
    assert_eq!(core.cell(point(&core, "LiftDistance.mm")).fresh_at, core.period());
}

#[test]
fn a_rule_part_stops_an_axis_in_the_period_its_input_arrives() {
    fn door_open(_: &mut Fake, _: &[u8], inputs: &mut [u8]) {
        inputs.copy_from_slice(&[0, 0, 7, 1, 1, 0]);
    }
    let mut ring = ring();
    let mut core = build(machine(client_points()), &mut ring).unwrap();
    for (name, value) in [("Sled.goal", 500), ("Sled.velocity", 1), ("Sled.start", 1)] {
        let target = core.point(name).unwrap();
        core.write(target, value);
    }
    for _ in 0..5 {
        core.step(&mut ring);
    }
    assert_eq!(core.cell(core.point("Sled.moving").unwrap()).value, 1);
    ring.0[3].exchange = door_open;
    core.step(&mut ring);
    assert_eq!(core.cell(core.point("Sled.moving").unwrap()).value, 0);
}

#[test]
fn a_point_nobody_provides_stops_the_start_naming_the_point() {
    let mut ring = ring();
    let mut client = client_points();
    client.retain(|name| *name != "LiftRight.inhibit");
    let error = build(machine(client), &mut ring).err().unwrap();
    assert!(error.contains("LiftRight.inhibit"), "{error}");
}
