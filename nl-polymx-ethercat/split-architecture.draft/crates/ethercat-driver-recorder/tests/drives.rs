//! The recording of the drives' drivers and its replay, on the simulated ring of the PolyMX
//! machine.

use ethercat_devices_axis::ix7nh::SimIx7nh;
use ethercat_driver_recorder::{DriverRecording, Replayed, polymx::families_recorded, replay};
use ethercat_machine_file::{Families, Machine};
use ethercat_port::axis_part::MOVE_SPEED;
use ethercat_port::{AxisCommand, AxisState, Outcome, Value};
use ethercat_testkit::{CountingAllocator, Rig};
use polymx_machine::{CONFIG_OF_0_0_5, LIGHTS, PERIOD_US, SLED, families, function_block_types, translate};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// The machine's file without its function blocks: they refuse moves until a client is there
/// and the flipper is up.
fn machine_file() -> String {
    let read = |name: &str| std::fs::read_to_string(format!("{CONFIG_OF_0_0_5}/{name}")).unwrap();
    let files = ["machine.toml", "axis.toml", "light-lift.toml"].map(read);
    let translated = translate(&files[0], &files[1], &files[2], PERIOD_US).unwrap();
    let mut file: toml::Table = translated.machine.parse().unwrap();
    file.remove("function");
    file.to_string()
}

/// An empty directory of one test.
fn directory(test: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir(&path).unwrap();
    path
}

fn started(file: &Machine, families: &Families) -> Rig {
    let mut rig = Rig::new(file.config(families), families.simulated_ring(file).unwrap());
    rig.steps(3);
    rig
}

fn give(rig: &mut Rig, axis: &str, command: AxisCommand) {
    let outcome = rig.command(axis, Value::AxisCommand(command));
    assert_eq!(outcome, Some(Outcome::Applied), "{axis}: {command:?}");
}

fn until(rig: &mut Rig, axis: &str, state: AxisState) {
    rig.step_until("the axis gets to the state", 2000, |rig| rig.axis(axis).state == state);
}

fn enabled_and_homed(rig: &mut Rig, axis: &str) {
    give(rig, axis, AxisCommand::Enable);
    rig.step_until("the axis is powered", 100, |rig| rig.axis(axis).state != AxisState::Disabled);
    give(rig, axis, AxisCommand::Home);
    until(rig, axis, AxisState::Idle);
}

fn move_to(position: i32) -> AxisCommand {
    AxisCommand::MoveTo { position: position.into(), direction: None }
}

/// The drives at work: a move that is held and resumed, one that is replaced, one that is
/// stopped, both lights, failed exchanges, and the sled's drive without its supply for a while.
fn use_the_drives(rig: &mut Rig) {
    enabled_and_homed(rig, SLED);
    rig.command(&format!("{SLED}.{MOVE_SPEED}"), Value::Float(Some(200.0)));
    give(rig, SLED, move_to(300));
    rig.steps(30);
    give(rig, SLED, AxisCommand::Hold);
    rig.step_until("the sled stands held", 500, |rig| rig.axis(SLED).held && rig.axis(SLED).speed == 0);
    rig.steps(20);
    give(rig, SLED, AxisCommand::Resume);
    rig.steps(20);
    give(rig, SLED, move_to(100));
    until(rig, SLED, AxisState::Idle);
    for light in LIGHTS {
        enabled_and_homed(rig, light);
        give(rig, light, move_to(10_000));
        rig.steps(10);
        give(rig, light, AxisCommand::Stop);
        until(rig, light, AxisState::Idle);
    }
    rig.sim.set_failing(true);
    rig.steps(5);
    rig.sim.set_failing(false);
    rig.steps(20);

    let drive = rig.port.description.target(SLED).unwrap();
    let drive = rig.port.description.targets[usize::from(drive)].device.unwrap();
    rig.sim.lose_supply(drive);
    rig.steps(100);
    rig.sim.return_supply(drive);
    rig.step_until("the machine is in control again", 1000, Rig::in_control);
    enabled_and_homed(rig, SLED);
    give(rig, SLED, move_to(50));
    until(rig, SLED, AxisState::Idle);
    give(rig, SLED, AxisCommand::Disable);
    rig.steps(20);
}

fn recorded(test: &str, use_them: impl FnOnce(&mut Rig)) -> String {
    let path = directory(test).join("drives.txt");
    let (recording, writer) = DriverRecording::start(&path).unwrap();
    let file = Machine::parse(&machine_file()).unwrap();
    use_them(&mut started(&file, &families_recorded(&recording)));
    drop(writer);
    std::fs::read_to_string(path).unwrap()
}

fn replayed(recording: &str) -> Replayed {
    let file = Machine::parse(&machine_file()).unwrap();
    replay(recording, &file, file.config(&families())).unwrap()
}

#[test]
fn the_same_drivers_send_in_a_replay_what_they_sent_on_the_ring() {
    let recording = recorded("same", use_the_drives);
    let replayed = replayed(&recording);
    assert_eq!(replayed.otherwise, []);
    assert_eq!(replayed.left_out, 0);
    assert_eq!(replayed.text, recording);
    let commands: Vec<_> = replayed.commands.values().flat_map(|given| given.keys()).collect();
    for command in ["enable", "disable", "home", "move-to", "hold", "resume", "stop"] {
        assert!(commands.iter().any(|given| *given == command), "{command}");
    }
    assert_eq!(replayed.sent.len(), 2);
    let set_ups = recording.lines().filter(|line| line.ends_with(" startup PreOp"));
    assert_eq!(set_ups.count(), 4);
}

/// The recording with the last line that has `call` altered.
fn altered(recording: &str, call: &str, alter: impl Fn(&str) -> String) -> String {
    let mut lines: Vec<String> = recording.lines().map(str::to_owned).collect();
    let last = lines.iter().rposition(|line| line.contains(call)).unwrap();
    lines[last] = alter(&lines[last]);
    lines.join("\n") + "\n"
}

#[test]
fn a_replay_reports_an_image_a_command_or_a_set_up_that_differs() {
    let recording = recorded("differs", use_the_drives);
    let image = altered(&recording, " encode ", |line| {
        let (before, last) = line.split_at(line.len() - 2);
        format!("{before}{:02x}", !u8::from_str_radix(last, 16).unwrap())
    });
    let refused = altered(&recording, " move-to ", |line| line.replace("-> ok", "-> OutOfRange"));
    let written = altered(&recording, " sdo-write ", |line| line.replace("sdo-write ", "sdo-write f"));
    assert_eq!(replayed(&image).otherwise.len(), 1);
    assert_eq!(replayed(&refused).otherwise.len(), 1);
    assert!(!replayed(&written).otherwise.is_empty());
}

#[test]
fn a_replay_refuses_a_line_it_cannot_read() {
    let recording = recorded("unreadable", |_| {});
    let file = Machine::parse(&machine_file()).unwrap();
    let broken = recording + "iX7NH#0 no-such-call\n";
    assert!(replay(&broken, &file, file.config(&families())).is_err());
}

#[test]
fn recording_allocates_nothing_in_a_period() {
    recorded("allocations", |rig| {
        enabled_and_homed(rig, SLED);
        give(rig, SLED, move_to(300));
        for _ in 0..50 {
            assert_eq!(rig.step_counting_allocations(), 0);
        }
        rig.send(SLED, Value::AxisCommand(AxisCommand::Hold));
        assert_eq!(rig.step_counting_allocations(), 0);
    });
}

#[test]
fn the_drives_behave_with_a_recording_as_without() {
    let position = |rig: &mut Rig| {
        enabled_and_homed(rig, SLED);
        give(rig, SLED, move_to(300));
        rig.steps(40);
        let target = rig.port.description.target(SLED).unwrap();
        let drive = rig.port.description.targets[usize::from(target)].device.unwrap();
        rig.sim.with_device::<SimIx7nh, _>(drive, |drive| drive.position_uu())
    };
    let mut with = None;
    recorded("with", |rig| with = Some(position(rig)));
    let file = Machine::parse(&machine_file()).unwrap();
    assert_eq!(with, Some(position(&mut started(&file, &families()))));
}

#[test]
fn a_killed_recording_server_leaves_a_recording_that_can_be_replayed() {
    let directory = directory("server");
    let translated = {
        let read = |name: &str| std::fs::read_to_string(format!("{CONFIG_OF_0_0_5}/{name}")).unwrap();
        translate(&read("machine.toml"), &read("axis.toml"), &read("light-lift.toml"), PERIOD_US)
    };
    let machine = directory.join("machine.toml");
    std::fs::write(&machine, translated.unwrap().machine).unwrap();
    let mut server = Command::new(env!("CARGO_BIN_EXE_polymx-server-recording"))
        .arg(&machine)
        .args(["--sim", "--address", "127.0.0.1:0", "--record-in"])
        .arg(&directory)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // The server prints its address once the ring is up.
    BufReader::new(server.stdout.take().unwrap()).read_line(&mut String::new()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    server.kill().unwrap();
    server.wait().unwrap();

    let files = std::fs::read_dir(&directory).unwrap().map(|file| file.unwrap().path());
    let recording = files
        .into_iter()
        .find(|path| {
            path.file_name().is_some_and(|name| name.to_string_lossy().starts_with("drives-"))
                && path.extension().is_some_and(|e| e == "txt")
        })
        .unwrap();
    let file = Machine::load(&recording.with_extension("toml")).unwrap();
    let mut config = file.config(&families());
    file.function_blocks(&mut config, &function_block_types());
    let replayed = replay(&std::fs::read_to_string(&recording).unwrap(), &file, config).unwrap();
    assert_eq!(replayed.otherwise, []);
    assert!(replayed.sent.values().all(|sent| *sent > 10), "{:?}", replayed.sent);
}
