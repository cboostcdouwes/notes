//! Puts the draft seam through its use: startup of the five device shapes on a fake ring, then
//! periods with commands. The fakes stand for simulated devices and call no driver code.
use seam_draft::core_seam::*;
use seam_draft::devices::{dual_axis, io_link, safety_plc, single_axis, terminal};
use std::alloc::{GlobalAlloc, Layout, System};
mod common;
use common::*;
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

fn table(pairs: &[(&str, &str)]) -> Table {
    pairs.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect()
}

fn kinds() -> Kinds {
    Kinds::default()
        .with(terminal::Terminals)
        .with(single_axis::SingleAxis)
        .with(dual_axis::DualAxis)
        .with(safety_plc::SafetyPlc)
        .with(io_link::IoLinkMaster::default().sensor(io_link::Ilr1040))
}

fn machine() -> Vec<DeviceEntry> {
    let entry = |position, model: &str, config| DeviceEntry { position, model: model.into(), config };
    vec![
        entry(0, "EL4002", table(&[("channels", "0:Valve")])),
        entry(1, "iX7NH", table(&[("axis", "Sled")])),
        entry(2, "ECOMODUL", table(&[("axes", "LiftLeft,LiftRight")])),
        entry(3, "EK1960", table(&[("inputs", "Start,Stop"), ("blocks", "EStop,Door")])),
        entry(4, "EL6224", table(&[("ports", "0:ILR1040:SledDistance,2:ILR1040:LiftDistance")])),
    ]
}

#[test]
fn the_five_device_shapes_start_and_run_through_one_seam() {
    let mut ring = ring();
    let mut core = build(&machine(), &kinds(), &mut ring).unwrap();

    // Startup reached each device at the moments it needs.
    assert!(ring.0[0].writes.contains(&(0x8000, 0x05)), "terminal startup SDO");
    assert_eq!(ring.0[1].registers, [0x0806], "register write before SAFE-OP");
    assert!(ring.0[4].writes.contains(&(0x8020, 0x28)), "port setting written after OP");

    let target = |core: &Core, name: &str| core.target(name).unwrap();
    let (sled, left, left_enable, right) = (target(&core, "Sled"), target(&core, "LiftLeft"), target(&core, "LiftLeftEnable"), target(&core, "LiftRight"));
    assert_eq!(core.kind(sled), core.kind(left), "one kind for both drives' axes");

    // A command with arguments; a second axis of the same device is refused until enabled.
    let refused = core.step(&mut ring, &[
        (sled, Value::MoveTo { position: 50, velocity: 10 }),
        (left_enable, Value::Digital(true)),
        (left, Value::MoveTo { position: 7, velocity: 1 }),
        (right, Value::MoveTo { position: 9, velocity: 1 }),
    ]);
    assert_eq!(refused, 1);

    let before = ALLOCATIONS.load(Ordering::Relaxed);
    for _ in 0..1000 {
        core.step(&mut ring, &[]);
    }
    assert_eq!(ALLOCATIONS.load(Ordering::Relaxed), before, "a period allocates");

    assert_eq!(core.reading(sled).value, Some(Value::Axis { position: 50, moving: false, fault: false }));
    assert_eq!(core.reading(left).value, Some(Value::Axis { position: 7, moving: false, fault: false }));
    assert_eq!(core.reading(right).value, Some(Value::Axis { position: 0, moving: false, fault: false }));
    assert_eq!(core.reading(target(&core, "Stop")).value, Some(Value::Digital(true)));
    assert_eq!(core.reading(target(&core, "Door")).value, Some(Value::Block { state: 3, diagnosis: 0 }));
    assert_eq!(core.reading(target(&core, "LiftDistance")).value, Some(Value::Distance { mm: 88 }));

    // An unplugged sensor stops being fresh while its master and the other port stay fresh.
    ring.0[4].plugged = false;
    core.step(&mut ring, &[]);
    assert!(core.reading(target(&core, "SledDistance")).fresh_at < Some(core.period()));
    assert_eq!(core.reading(target(&core, "LiftDistance")).fresh_at, Some(core.period()));
}

#[test]
fn a_mapping_the_drive_refuses_changes_the_image_the_driver_expects() {
    let mut ring = ring();
    ring.0[1].refuses.push((0x1a01, 1));
    ring.0[1].image = Image { inputs: 6, outputs: 10 };
    assert!(build(&machine(), &kinds(), &mut ring).is_ok());
}

#[test]
fn a_layout_that_differs_from_the_machine_file_stops_the_start_naming_the_device() {
    let mut ring = ring();
    ring.0[3].objects.insert((0xf100, 0), vec![3]);
    let error = build(&machine(), &kinds(), &mut ring).err().unwrap();
    assert!(error.contains("EK1960 at 3"), "{error}");
}

#[test]
fn a_drive_fault_is_reported_once_as_a_condition_of_that_device() {
    fn faulted(_: &mut Fake, _: &[u8], inputs: &mut [u8]) {
        inputs[0..2].copy_from_slice(&0x0008u16.to_le_bytes());
    }
    let mut ring = ring();
    ring.0[1].exchange = faulted;
    let mut core = build(&machine(), &kinds(), &mut ring).unwrap();
    core.step(&mut ring, &[]);
    assert_eq!(core.events, [Event { device: 1, code: "drive_fault" }]);
    core.step(&mut ring, &[]);
    assert!(core.events.is_empty());
}
