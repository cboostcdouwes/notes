//! The program, on a simulated machine: recorded while it is commanded and loses its ring, and played
//! back to a client with what went over the ring beside it.

use ethercat_devices_axis::ecomodul::{EcomodulFactory, SimEcomodul};
use ethercat_frontend::{ClientLimits, start};
use ethercat_grpc::proto::machine_client::MachineClient;
use ethercat_grpc::proto::value::Is;
use ethercat_grpc::proto::{
    AxisCommand, AxisState, Commands, DescribeRequest, Float, MoveTo, Nothing, ObjectRequest, Outcome, Readings,
    RegisterWrite, TargetNames, TargetValue, Told, Value, axis_command,
};
use ethercat_grpc::{ExtraServices, ServiceOptions, VERSION_KEY, serve, version};
use ethercat_machine_file::Families;
use ethercat_port::bus_target::EXCHANGE_FAILED;
use ethercat_port::{Limits, Quantity};
use ethercat_realtime::{AxisSetup, CycleThread, Homing, HomingMethod, RealtimeConfig, Side, SimBus, SimHandle};
use ethercat_recorder::{Control, Recording, RingRecording};
use ethercat_testkit::{ring, wait_until_in_control};
use flate2::read::GzDecoder;
use std::fs::File;
use std::io::{BufRead, BufReader, Lines};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tonic::transport::Channel;
use tonic::{Code, Request};

const PROGRAM: &str = env!("CARGO_BIN_EXE_ethercat-recorder");
const LIGHTS: &str = include_str!("../../ethercat-devices-axis/tests/machines/lights.toml");
const LIGHT: &str = "Light1";
/// Longer than anything here takes.
const IN_TIME: Duration = Duration::from_secs(20);
/// Longer than the recorder takes between two readings of all targets.
const READ_BY_THE_RECORDER: Duration = Duration::from_millis(300);

/// Two lights on a simulated drive, behind the interface.
struct SimulatedLights {
    ring: SimHandle,
    ring_recording: RingRecording,
    cycle: CycleThread,
    address: String,
    stop: oneshot::Sender<()>,
    serving: JoinHandle<()>,
}

impl SimulatedLights {
    /// Served, with its ring recorded in this directory.
    async fn start(record_in: &Path) -> SimulatedLights {
        let families = Families::new().family(EcomodulFactory);
        let mut config = ethercat_machine_file::config(LIGHTS, &families).unwrap();
        let at_the_limit_switch = HomingMethod::LimitSwitch { at: Side::Positive, at_index_pulse: false };
        let homing = Homing::new(at_the_limit_switch, 40_000.0).zero_speed(800.0).acceleration(400_000.0);
        for light in [LIGHT, "Light2"] {
            let axis = config.axis(light);
            config.configure(axis, AxisSetup::default().homing(homing));
            config.limit(axis, Quantity::Position, Limits::between(0, 600_000));
            config.limit(axis, Quantity::Speed, Limits { min: None, max: Some(40_000.0) });
            config.limit(axis, Quantity::Acceleration, Limits { min: None, max: Some(400_000.0) });
        }
        let (bus, ring) = SimBus::with_ring(ring![SimEcomodul::new()], config.period());
        let ring_recording = RingRecording::start(record_in).unwrap();
        let bus = ring_recording.of(bus);
        let (port, cycle) = ethercat_realtime::start(config, bus, RealtimeConfig::default()).unwrap();
        ring_recording.belongs_to(port.description.boot_id);
        wait_until_in_control(&ring);
        let clients = start(port, Vec::new(), ClientLimits::default()).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (stop, stopped) = oneshot::channel();
        let until = async { drop(stopped.await) };
        let served = serve(clients, ServiceOptions::default(), ExtraServices::default(), listener, until);
        let serving = tokio::spawn(async { served.await.unwrap() });
        SimulatedLights { ring, ring_recording, cycle, address, stop, serving }
    }

    async fn end(self) {
        self.stop.send(()).unwrap();
        self.serving.await.unwrap();
        self.cycle.stop();
        self.cycle.join();
        drop(self.ring_recording);
    }
}

/// The program, which ends with the test.
struct Running {
    program: Child,
    says: Lines<BufReader<ChildStdout>>,
}

impl Running {
    fn start(arguments: &[&str]) -> Running {
        let mut program = Command::new(PROGRAM).args(arguments).stdout(Stdio::piped()).spawn().unwrap();
        let says = BufReader::new(program.stdout.take().unwrap()).lines();
        Running { program, says }
    }

    fn records(address: &str, file: &Path) -> Running {
        Running::start(&["record", "--server", address, file.to_str().unwrap()])
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

struct Client {
    machine: MachineClient<Channel>,
    targets: Vec<String>,
}

impl Client {
    async fn of(address: &str) -> Client {
        let mut machine = MachineClient::connect(format!("http://{address}")).await.unwrap();
        let described = machine.describe(DescribeRequest {}).await.unwrap().into_inner();
        Client { machine, targets: described.targets.into_iter().map(|target| target.name).collect() }
    }

    async fn read(&mut self, targets: &[String]) -> Vec<Told> {
        let Readings { readings } =
            self.machine.read(TargetNames { targets: targets.to_vec() }).await.unwrap().into_inner();
        readings
    }

    async fn command(&mut self, target: &str, is: Is) -> Outcome {
        let command = TargetValue { target: target.to_owned(), value: Some(Value { is: Some(is) }) };
        let mut request = Request::new(Commands { commands: vec![command] });
        request.metadata_mut().insert(VERSION_KEY, version::current().parse().unwrap());
        self.machine.command(request).await.unwrap().into_inner()
    }

    async fn applied(&mut self, target: &str, is: Is) {
        let outcome = self.command(target, is).await;
        assert!(outcome.rejection.is_none(), "{outcome:?}");
    }

    async fn axis_is(&mut self, state: AxisState) {
        while self.read(&[LIGHT.to_owned()]).await[0].reading.unwrap().value.unwrap().is != Some(Is::Axis(state.into()))
        {
            sleep(Duration::from_millis(10)).await;
        }
    }
}

fn float(value: f64) -> Is {
    Is::Float(Float { value: Some(value) })
}

fn axis(is: axis_command::Is) -> Is {
    Is::AxisCommand(AxisCommand { is: Some(is) })
}

fn ages(told: &[Told]) -> Vec<(&str, Option<Value>, Option<u64>)> {
    let age = |told: &Told| told.reading.unwrap().fresh_at.map(|fresh_at| told.period - fresh_at);
    told.iter().map(|told| (told.target.as_str(), told.reading.unwrap().value, age(told))).collect()
}

/// The recording in a file, once it holds one.
fn read(file: &Path) -> Option<Recording> {
    Recording::read(File::open(file).ok()?).ok()
}

/// What a client of the machine read now and then, and one of a player reads at the same moments.
#[tokio::test(flavor = "multi_thread")]
async fn a_machine_that_was_recorded_plays_back_as_its_clients_saw_it() {
    timeout(IN_TIME, async {
        let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
        let [whole, killed] = ["whole", "killed"].map(|name| folder.join(format!("{name}-{}", std::process::id())));
        let [ring_folder, another_folder] =
            ["ring", "another"].map(|name| folder.join(format!("{name}-{}", std::process::id())));
        for folder in [&ring_folder, &another_folder] {
            std::fs::create_dir(folder).unwrap();
        }
        let lights = SimulatedLights::start(&ring_folder).await;
        let mut recorder = Running::records(&lights.address, &whole);
        let to_be_killed = Running::records(&lights.address, &killed);
        while [&whole, &killed].iter().any(|file| read(file).is_none()) {
            sleep(READ_BY_THE_RECORDER).await;
        }
        let mut client = Client::of(&lights.address).await;
        let targets = client.targets.clone();
        let mut saw = Vec::new();

        client.applied(LIGHT, axis(axis_command::Is::Enable(Nothing {}))).await;
        client.axis_is(AxisState::NotHomed).await;
        client.applied(LIGHT, axis(axis_command::Is::Home(Nothing {}))).await;
        client.axis_is(AxisState::Homing).await;
        saw.push(client.read(&targets).await);
        client.axis_is(AxisState::Idle).await;
        client.applied(&format!("{LIGHT}.move_speed"), float(40_000.0)).await;
        client.applied(LIGHT, axis(axis_command::Is::MoveTo(MoveTo { position: 500_000.0, direction: None }))).await;
        for _ in 0..5 {
            sleep(Duration::from_millis(37)).await;
            saw.push(client.read(&targets).await);
        }
        sleep(READ_BY_THE_RECORDER).await;
        drop(to_be_killed);
        lights.ring.set_failing(true);
        sleep(READ_BY_THE_RECORDER).await;
        saw.push(client.read(&targets).await);
        let stale = ages(saw.last().unwrap()).iter().filter(|(_, _, age)| age.is_some_and(|age| age > 2)).count();
        assert!(stale > 0, "nothing of the ring is stale without it");
        sleep(READ_BY_THE_RECORDER).await;
        lights.ring.set_failing(false);
        sleep(READ_BY_THE_RECORDER).await;
        saw.push(client.read(&targets).await);
        sleep(READ_BY_THE_RECORDER).await;
        lights.end().await;
        assert!(recorder.program.wait().unwrap().success());

        let recording = read(&whole).unwrap();
        assert!(recording.ended.is_some());
        let killed = read(&killed).unwrap();
        assert!(killed.ended.is_none());
        let before_the_kill = saw[5][0].period;
        assert!(killed.end >= before_the_kill, "{} is before {before_the_kill}", killed.end);

        let ring = std::fs::read_dir(&ring_folder).unwrap().next().unwrap().unwrap().path();
        let [whole, ring] = [&whole, &ring].map(|file| file.to_str().unwrap());
        let mut player = Running::start(&["play", whole, "--address", "127.0.0.1:0", "--ring", ring]);
        let served = player.says.nth(1).expect("the player says where it serves").unwrap();
        let mut client = Client::of(served.rsplit(' ').next().unwrap()).await;
        client.applied(Control::Playing.name(), Is::Boolean(false)).await;
        let period = recording.description.period_us as f64 / 1e6;
        // Last first: every jump but the first goes back.
        for saw in saw.iter().rev() {
            let at = (saw[0].period - recording.start) as f64 * period;
            client.applied(Control::Position.name(), float(at)).await;
            assert_eq!(ages(&client.read(&targets).await), ages(saw), "at {at} s");
        }

        for target in &targets {
            assert!(client.command(target, Is::Boolean(true)).await.rejection.is_some(), "{target}");
        }
        let object = client.machine.read_object(ObjectRequest::default()).await.unwrap_err();
        let register = client.machine.write_register(RegisterWrite::default()).await.unwrap_err();
        assert_eq!([object.code(), register.code()], [Code::PermissionDenied; 2]);

        // Each exchange that failed or succeeded again is in the period in which the clients read so.
        let lines = std::io::read_to_string(GzDecoder::new(File::open(ring).unwrap())).unwrap();
        let place = targets.iter().position(|target| target == EXCHANGE_FAILED).unwrap();
        let failed = |period| recording.reading(place, period).value.unwrap().is == Some(Is::Boolean(true));
        let exchanges = lines.lines().filter(|line| line.contains(" - exchange "));
        let mut changes = 0;
        for line in exchanges {
            let period = line.split(' ').next().unwrap().parse().unwrap();
            if (recording.start + 1..=recording.end).contains(&period) {
                assert_eq!(
                    [failed(period - 1), failed(period)],
                    [!line.contains("Err"), line.contains("Err")],
                    "{line}"
                );
                changes += 1;
            }
        }
        assert!(changes >= 2, "{lines}");

        // At every jump the player printed the state of the ring there.
        player.program.kill().unwrap();
        let printed: Vec<String> = player.says.by_ref().map(Result::unwrap).collect();
        for saw in &saw {
            let there = format!("-- period {}", saw[0].period);
            let at = printed.iter().position(|line| *line == there).unwrap_or_else(|| panic!("{there}: {printed:?}"));
            let state = printed[at + 1..].iter().take_while(|line| !line.starts_with("--"));
            assert_eq!(state.filter(|line| line.contains(" 0 inputs ")).count(), 1, "{there}");
        }
        // One of another start is refused.
        let another = SimulatedLights::start(&another_folder).await;
        another.end().await;
        let of_another = std::fs::read_dir(&another_folder).unwrap().next().unwrap().unwrap().path();
        let mut refused =
            Running::start(&["play", whole, "--address", "127.0.0.1:0", "--ring", of_another.to_str().unwrap()]);
        assert!(!refused.program.wait().unwrap().success());
    })
    .await
    .expect("in time");
}
