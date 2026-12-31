//! The ILR1040: what its six octets read as. The layout is that of the sensor's manual, page 5: a
//! signed 32-bit count, highest octet first; a scale octet, -3 for a count in millimeters; an octet
//! of flags with the two switching signals in bits 0 and 1 and the quality in bits 2 and 3.

use ethercat_devices_iolink::smart_sensor::{Measured, SimProfileSensor};
use ethercat_devices_iolink::{ILR1040, IoLinkSensor, PortSettings, SignalContent, SimIoLinkSensor};
use ethercat_port::Value;
use std::time::Duration;

/// The counts the manual gives for a distance too near, too far, and for no measurement.
const TOO_NEAR: i32 = -2_147_483_640;
const TOO_FAR: i32 = 2_147_483_640;
const NO_MEASUREMENT: i32 = 2_147_483_644;

/// The highest count that is a measurement, and the lowest with a minus (the Smart Sensor
/// Profile's table B.8).
const HIGHEST_COUNT: i32 = 2_147_482_880;

/// What the sensor's signals read after these octets, by name; the distance first.
struct Decoded {
    distance: Option<f64>,
    others: Vec<(&'static str, Value)>,
}

impl Decoded {
    fn of(octets: &[u8]) -> Decoded {
        let signals = ILR1040.table().signals;
        let values: Vec<Value> = signals.iter().map(|signal| signal.content.read(octets).unwrap()).collect();
        let Value::Float(distance) = values[0] else {
            panic!("the first signal reads {:?}", values[0]);
        };
        let others = signals.iter().map(|signal| signal.name).zip(values).skip(1);
        Decoded { distance, others: others.collect() }
    }

    fn other(&self, name: &str) -> Value {
        let found = self.others.iter().find(|(other, _)| *other == name);
        found.unwrap_or_else(|| panic!("no signal {name}")).1
    }

    fn quality(&self) -> Value {
        self.other("quality")
    }

    fn switching(&self) -> [Value; 2] {
        ["SSC.1", "SSC.2"].map(|name| self.other(name))
    }

    /// Whether the distance is too near, and whether it is too far.
    fn out_of_range(&self) -> [Value; 2] {
        ["below_range", "above_range"].map(|name| self.other(name))
    }
}

fn levels(levels: [bool; 2]) -> [Value; 2] {
    levels.map(Value::Boolean)
}

/// The sensor's octets with its own scale.
fn octets(count: i32, flags: u8) -> [u8; 6] {
    let [a, b, c, d] = count.to_be_bytes();
    [a, b, c, d, 0xFD, flags]
}

#[test]
fn octets_the_real_sensors_sent_read_as_the_manual_lays_them_out() {
    // 0x69F is 1695. The flags 0x08 are a quality of 2 and no switching signal.
    let ordinary = Decoded::of(&[0x00, 0x00, 0x06, 0x9F, 0xFD, 0x08]);
    assert_eq!(ordinary.distance, Some(1695.0));
    assert_eq!(ordinary.quality(), Value::Integer(2));
    assert_eq!(ordinary.switching(), levels([false, false]));
    assert_eq!(ordinary.out_of_range(), levels([false, false]));

    // At an object's edge, then with the object nearer than 10 mm.
    let no_measurement = [0x7F, 0xFF, 0xFF, 0xFC, 0xFD, 0x00];
    let too_near = [0x80, 0x00, 0x00, 0x08, 0xFD, 0x00];
    for (octets, sides) in [(no_measurement, [false, false]), (too_near, [true, false])] {
        let decoded = Decoded::of(&octets);
        assert_eq!(decoded.distance, None, "{octets:02X?}");
        assert_eq!(decoded.quality(), Value::Integer(0), "{octets:02X?}");
        assert_eq!(decoded.switching(), levels([false, false]), "{octets:02X?}");
        assert_eq!(decoded.out_of_range(), levels(sides), "{octets:02X?}");
    }
}

#[test]
fn the_distance_is_exactly_the_count_in_millimeters() {
    let distance = ILR1040.table().signals[0];
    assert!(matches!(distance.content, SignalContent::Measured(_)));
    assert_eq!(distance.unit, Some("mm"));
    let around = |count: i32| count - 5_000..=count + 5_000;
    let at_the_ends = [-HIGHEST_COUNT..=-HIGHEST_COUNT + 10_000, HIGHEST_COUNT - 10_000..=HIGHEST_COUNT];
    let between = (-HIGHEST_COUNT..=HIGHEST_COUNT).step_by(99_991);
    for count in at_the_ends.into_iter().flatten().chain(around(0)).chain(between) {
        assert_eq!(Decoded::of(&octets(count, 0)).distance, Some(f64::from(count)));
    }
}

#[test]
fn too_near_and_too_far_are_no_distance_and_the_condition_of_their_side() {
    for (count, sides) in [(TOO_NEAR, [true, false]), (TOO_FAR, [false, true]), (NO_MEASUREMENT, [false, false])] {
        let decoded = Decoded::of(&octets(count, 0));
        assert_eq!(decoded.distance, None, "{count}");
        assert_eq!(decoded.out_of_range(), levels(sides), "{count}");
    }
}

#[test]
fn the_switching_signals_are_bits_0_and_1_of_the_flags_whatever_the_others_are() {
    for flags in 0..=u8::MAX {
        let bits = [flags & 0b01 != 0, flags & 0b10 != 0];
        assert_eq!(Decoded::of(&octets(0, flags)).switching(), levels(bits), "{flags:#010b}");
    }
}

#[test]
fn the_quality_is_the_number_in_bits_2_and_3_of_the_flags_whatever_the_others_are() {
    for flags in 0..=u8::MAX {
        let number = i64::from(flags / 4 % 4);
        assert_eq!(Decoded::of(&octets(0, flags)).quality(), Value::Integer(number), "{flags:#010b}");
    }
}

#[test]
fn a_port_is_set_up_with_the_numbers_the_fitted_sensors_run_with() {
    // As in `profiles/ilr1040.toml` of 0.0.5.
    let told = PortSettings {
        device_id: 8_019_003,
        vendor_id: 1062,
        version: 0x11,
        min_cycle_time: 40,
        // Six octets, and two bits.
        pd_in_length: 0x85,
        pd_out_length: 0x02,
    };
    assert_eq!(ILR1040.table().settings, told);
}

#[test]
fn the_simulated_sensor_sends_the_octets_the_manual_describes() {
    let sent = |distance, switching, quality| {
        let mut sim = SimProfileSensor::new(&ILR1040);
        (sim.channels[0].measured, sim.channels[0].switching) = (distance, switching);
        sim.own_numbers = vec![quality];
        let mut process_data = [0xFF; 6];
        assert_eq!(sim.process_data_bytes(), process_data.len());
        sim.exchange(Duration::ZERO, &[], &mut process_data);
        process_data
    };
    let none = [false, false];
    assert_eq!(sent(Measured::Value(1.695), none, 2), [0x00, 0x00, 0x06, 0x9F, 0xFD, 0x08]);
    assert_eq!(sent(Measured::Value(-0.002), [true, false], 3), [0xFF, 0xFF, 0xFF, 0xFE, 0xFD, 0x0D]);
    assert_eq!(sent(Measured::BelowRange, [false, true], 0), [0x80, 0x00, 0x00, 0x08, 0xFD, 0x02]);
    assert_eq!(sent(Measured::AboveRange, none, 1), [0x7F, 0xFF, 0xFF, 0xF8, 0xFD, 0x04]);
    assert_eq!(sent(Measured::Nothing, none, 0), [0x7F, 0xFF, 0xFF, 0xFC, 0xFD, 0x00]);
}
