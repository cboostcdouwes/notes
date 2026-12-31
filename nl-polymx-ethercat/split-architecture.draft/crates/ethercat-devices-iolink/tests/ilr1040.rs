//! The ILR1040: what its six octets read as. The layout is that of the sensor's manual, page 5: a
//! signed 32-bit count, highest octet first; a scale octet, -3 for a count in millimeters; an octet
//! of flags with the two switching signals in bits 0 and 1 and the quality in bits 2 and 3.

use ethercat_devices_iolink::smart_sensor::{Measured, SimProfileSensor};
use ethercat_devices_iolink::{ILR1040, IoLinkSensor, PortSettings, SimIoLinkSensor};
use ethercat_port::Value;
use rstest::rstest;
use std::time::Duration;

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

/// The first three as real sensors sent them: at an ordinary distance, at an object's edge, and with
/// the object nearer than 10 mm.
#[rstest]
#[case::ordinary([0x00, 0x00, 0x06, 0x9F, 0xFD, 0x08], Some(1695.0), 2, [false, false])]
#[case::no_measurement([0x7F, 0xFF, 0xFF, 0xFC, 0xFD, 0x00], None, 0, [false, false])]
#[case::too_near([0x80, 0x00, 0x00, 0x08, 0xFD, 0x00], None, 0, [true, false])]
#[case::too_far([0x7F, 0xFF, 0xFF, 0xF8, 0xFD, 0x00], None, 0, [false, true])]
fn the_sensors_octets_read_as_the_manual_lays_them_out(
    #[case] octets: [u8; 6],
    #[case] distance: Option<f64>,
    #[case] quality: i64,
    #[case] too_near_and_too_far: [bool; 2],
) {
    let decoded = Decoded::of(&octets);
    assert_eq!(decoded.distance, distance);
    assert_eq!(decoded.quality(), Value::Integer(quality));
    assert_eq!(decoded.switching(), levels([false, false]));
    assert_eq!(decoded.out_of_range(), levels(too_near_and_too_far));
}

#[test]
fn the_flags_are_the_switching_signals_in_bits_0_and_1_and_the_quality_in_bits_2_and_3() {
    for flags in 0..=u8::MAX {
        let decoded = Decoded::of(&[0, 0, 0, 0, 0xFD, flags]);
        assert_eq!(decoded.switching(), levels([flags & 0b01 != 0, flags & 0b10 != 0]), "{flags:#010b}");
        assert_eq!(decoded.quality(), Value::Integer(i64::from(flags / 4 % 4)), "{flags:#010b}");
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
