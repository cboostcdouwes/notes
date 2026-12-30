//! The Smart Sensor Profile's process data structures, octet by octet. The octets in these
//! tests are written out from the profile's annex C and tables B.8 and B.9.

use ethercat_devices_iolink::smart_sensor::{
    Input, Measured, MeasurementUnit, Output, ProfileSensor, SimProfileSensor,
};
use ethercat_devices_iolink::{IoLinkSensor, Signal, SignalKind, SimIoLinkSensor, pd_octets};
use ethercat_port::Value;
use std::time::Duration;

const INPUTS: [Input; 16] = [
    Input::Pdi8Bool1,
    Input::Pdi8Bool2,
    Input::Pdi32Int16Int8,
    Input::Pdi48Int32Int8,
    Input::Pdi32Msdc32_1,
    Input::Pdi64Msdc32_2,
    Input::Pdi96Msdc32_3,
    Input::Pdi128Msdc32_4,
    Input::Pdi48Msdc48_1,
    Input::Pdi96Msdc48_2,
    Input::Pdi144Msdc48_3,
    Input::Pdi192Msdc48_4,
    Input::Pdi48Msdcf1,
    Input::Pdi80Msdcf2,
    Input::Pdi112Msdcf3,
    Input::Pdi144Msdcf4,
];

const OUTPUTS: [Output; 8] = [
    Output::Pdo8Bool1,
    Output::Pdo8Bool2,
    Output::Pdo8Bool3,
    Output::Pdo8Bool4,
    Output::Pdo16Bool1,
    Output::Pdo16Bool2,
    Output::Pdo16Bool3,
    Output::Pdo16Bool4,
];

fn sensor(input: Input, output: Option<Output>, uncertainty: bool) -> ProfileSensor {
    ProfileSensor {
        model: "PROFILED",
        vendor_id: 9,
        device_id: 77,
        version: 0x11,
        min_cycle_time: 20,
        input,
        output,
        uncertainty,
        units: &[
            MeasurementUnit { name: "mm", power_from_device_unit: 0 },
            MeasurementUnit { name: "K", power_from_device_unit: 0 },
        ],
    }
}

fn plain(input: Input) -> ProfileSensor {
    sensor(input, None, false)
}

/// What the sensor's signals read after this input process data.
fn decoded(sensor: &ProfileSensor, process_data: &[u8]) -> Vec<Value> {
    let mut values: Vec<Value> =
        sensor.signals().iter().map(|signal| signal.kind.initial()).collect();
    sensor.decode(process_data, &mut values);
    values
}

fn measurements(values: &[Value]) -> Vec<Option<f64>> {
    values
        .iter()
        .filter_map(|value| match value {
            Value::Decimal(measurement) => Some(*measurement),
            _ => None,
        })
        .collect()
}

/// The values of a sensor's signals of one kind.
fn of_kind(sensor: &ProfileSensor, kind: SignalKind, values: &[Value]) -> Vec<bool> {
    let signals = sensor.signals();
    let of_kind = signals.iter().zip(values).filter(|(signal, _)| signal.kind == kind);
    of_kind.map(|(_, value)| *value == Value::Digital(true)).collect()
}

/// The levels a sensor sends that are no conditions: switching signals and uncertainty flags.
fn levels(sensor: &ProfileSensor, values: &[Value]) -> Vec<bool> {
    of_kind(sensor, SignalKind::DigitalIn, values)
}

/// For each sensor channel: whether its measurement lies below the sensor's range, and whether
/// above it.
fn out_of_range(sensor: &ProfileSensor, process_data: &[u8]) -> Vec<bool> {
    of_kind(sensor, SignalKind::Condition, &decoded(sensor, process_data))
}

fn names(sensor: &ProfileSensor) -> Vec<&'static str> {
    sensor.signals().iter().map(|signal| signal.name).collect()
}

// -- lengths --

#[test]
fn a_byte_wise_length_declares_one_octet_more_than_its_count() {
    assert_eq!(pd_octets(0x82), 3);
    assert_eq!(pd_octets(0x85), 6);
    assert_eq!(pd_octets(0x9F), 32);
    // Bits between the flag and the count are not part of it.
    assert_eq!(pd_octets(0xE5), 6);
}

#[test]
fn a_bit_wise_length_is_carried_in_as_many_whole_octets_as_hold_its_bits() {
    assert_eq!(pd_octets(0x00), 0);
    assert_eq!(pd_octets(0x01), 1);
    assert_eq!(pd_octets(0x08), 1);
    assert_eq!(pd_octets(0x09), 2);
    assert_eq!(pd_octets(0x10), 2);
}

#[test]
fn a_profile_sensors_settings_declare_the_octets_of_its_structures() {
    for input in INPUTS {
        let settings = plain(input).settings();
        assert_eq!(pd_octets(settings.pd_in_length), input.octets(), "{input:?}");
        assert_eq!(pd_octets(settings.pd_out_length), 0, "{input:?}");
    }
    for output in OUTPUTS {
        let settings = sensor(Input::Pdi8Bool1, Some(output), false).settings();
        assert_eq!(pd_octets(settings.pd_out_length), output.octets(), "{output:?}");
    }
}

// -- switching signals --

#[test]
fn a_switching_signal_is_bit_0_of_its_octet() {
    let sensor = plain(Input::Pdi8Bool1);
    assert_eq!(decoded(&sensor, &[0b01]), [Value::Digital(true)]);
    assert_eq!(decoded(&sensor, &[0b10]), [Value::Digital(false)]);
}

#[test]
fn two_switching_signals_are_bits_0_and_1_of_their_octet() {
    let sensor = plain(Input::Pdi8Bool2);
    assert_eq!(levels(&sensor, &decoded(&sensor, &[0b01])), [true, false]);
    assert_eq!(levels(&sensor, &decoded(&sensor, &[0b10])), [false, true]);
}

// -- measurements --

#[test]
fn a_16_bit_measurement_is_the_first_two_octets_highest_first() {
    let sensor = plain(Input::Pdi32Int16Int8);
    assert_eq!(measurements(&decoded(&sensor, &[0x12, 0x34, 0, 0])), [Some(4660.0)]);
    assert_eq!(measurements(&decoded(&sensor, &[0xFF, 0xFE, 0, 0])), [Some(-2.0)]);
}

#[test]
fn a_32_bit_measurement_is_the_first_four_octets_highest_first() {
    let sensor = plain(Input::Pdi48Int32Int8);
    assert_eq!(
        measurements(&decoded(&sensor, &[0x00, 0x01, 0x00, 0x02, 0, 0])),
        [Some(65538.0)]
    );
    assert_eq!(
        measurements(&decoded(&sensor, &[0xFF, 0xFF, 0xFF, 0xFE, 0, 0])),
        [Some(-2.0)]
    );
}

#[test]
fn an_integer_measurement_is_a_count_of_ten_to_the_power_of_its_scale_octet() {
    let narrow = plain(Input::Pdi32Int16Int8);
    // A scale of -3, then of 2.
    assert_eq!(measurements(&decoded(&narrow, &[0x04, 0xD2, 0xFD, 0])), [Some(1.234)]);
    assert_eq!(measurements(&decoded(&narrow, &[0xFF, 0xFB, 0x02, 0])), [Some(-500.0)]);
    let wide = plain(Input::Pdi48Msdc48_1);
    assert_eq!(measurements(&decoded(&wide, &[0, 0, 0, 0x07, 0xFF, 0])), [Some(0.7)]);
}

#[test]
fn a_floating_point_measurement_is_four_octets_highest_first_and_has_no_scale() {
    let sensor = plain(Input::Pdi48Msdcf1);
    // 1.5 is 0x3FC00000, -0.25 is 0xBE800000.
    assert_eq!(measurements(&decoded(&sensor, &[0x3F, 0xC0, 0, 0, 0, 0])), [Some(1.5)]);
    assert_eq!(measurements(&decoded(&sensor, &[0xBE, 0x80, 0, 0, 0xFF, 0])), [Some(-0.25)]);
}

#[test]
fn a_floating_point_value_within_the_limits_reads_and_every_other_reads_as_no_measurement() {
    let sensor = plain(Input::Pdi48Msdcf1);
    let read = |bits: u32| {
        let [a, b, c, d] = bits.to_be_bytes();
        measurements(&decoded(&sensor, &[a, b, c, d, 0, 0]))
    };
    // Table B.8: the upper and the lower limit.
    assert_eq!(read(0x7F00_0000), [Some(f64::from(f32::from_bits(0x7F00_0000)))]);
    assert_eq!(read(0xFF00_0000), [Some(f64::from(f32::from_bits(0xFF00_0000)))]);
    // Table B.9: both ends of the ranges of out of range (-), out of range (+) and no
    // measurement data.
    for substitute in [
        0xFF40_0000u32,
        0xFF4F_FFFF,
        0x7F40_0000,
        0x7F4F_FFFF,
        0x7F70_0000,
        0x7F7F_FFFF,
    ] {
        assert_eq!(read(substitute), [None], "{substitute:#010X}");
    }
    // Not a number, and infinity: not allowed in process data.
    assert_eq!(read(0x7FC0_0000), [None]);
    assert_eq!(read(0x7F80_0000), [None]);
}

#[test]
fn the_flags_of_floating_point_channels_share_the_last_two_octets() {
    // Channel 1's switching signals in bits 0 and 1, channel 2's in bits 2 and 3, then the
    // option bits in bits 4 and 5.
    let sensor = sensor(Input::Pdi80Msdcf2, None, true);
    let one = 1.0f32.to_be_bytes();
    let two = 2.0f32.to_be_bytes();
    let values = decoded(&sensor, &[&one[..], &two[..], &[0, 0b10_0110]].concat());
    assert_eq!(measurements(&values), [Some(1.0), Some(2.0)]);
    // Per channel: both switching signals, then the uncertainty flag.
    assert_eq!(levels(&sensor, &values), [false, true, false, true, false, true]);
}

#[test]
fn a_16_bit_value_within_the_limits_reads_and_every_other_reads_as_no_measurement() {
    let sensor = plain(Input::Pdi32Int16Int8);
    let read = |octets: [u8; 2]| measurements(&decoded(&sensor, &[octets[0], octets[1], 0, 0]));
    // Table B.8: the upper and the lower limit.
    assert_eq!(read([0x7D, 0x00]), [Some(32_000.0)]);
    assert_eq!(read([0x83, 0x00]), [Some(-32_000.0)]);
    // Table B.9: out of range (-), out of range (+), no measurement data.
    for substitute in [[0x80, 0x08], [0x7F, 0xF8], [0x7F, 0xFC]] {
        assert_eq!(read(substitute), [None], "{substitute:02X?}");
    }
    // Between a limit and the substitutes: not permitted.
    assert_eq!(read([0x7D, 0x01]), [None]);
    assert_eq!(read([0x82, 0xFF]), [None]);
}

#[test]
fn a_32_bit_value_within_the_limits_reads_and_every_other_reads_as_no_measurement() {
    let sensor = plain(Input::Pdi48Int32Int8);
    let read = |octets: [u8; 4]| {
        let [a, b, c, d] = octets;
        measurements(&decoded(&sensor, &[a, b, c, d, 0, 0]))
    };
    assert_eq!(read([0x7F, 0xFF, 0xFD, 0x00]), [Some(2_147_482_880.0)]);
    assert_eq!(read([0x80, 0x00, 0x03, 0x00]), [Some(-2_147_482_880.0)]);
    for substitute in [
        [0x80, 0x00, 0x00, 0x08],
        [0x7F, 0xFF, 0xFF, 0xF8],
        [0x7F, 0xFF, 0xFF, 0xFC],
    ] {
        assert_eq!(read(substitute), [None], "{substitute:02X?}");
    }
    assert_eq!(read([0x7F, 0xFF, 0xFD, 0x01]), [None]);
}

// -- the unit a measurement is given in --

/// A sensor whose first channel measures in another unit than it is given in.
fn given_in(input: Input, units: &'static [MeasurementUnit]) -> ProfileSensor {
    ProfileSensor { units, ..plain(input) }
}

/// From a device that measures in meters.
const MILLIMETERS: &[MeasurementUnit] = &[MeasurementUnit { name: "mm", power_from_device_unit: 3 }];
/// From a device that measures in micrometers.
const MILLIMETERS_OF_MICROMETERS: &[MeasurementUnit] =
    &[MeasurementUnit { name: "mm", power_from_device_unit: -3 }];

#[test]
fn a_measurement_is_given_in_the_stated_unit_and_each_channel_in_its_own() {
    // The count 1234 with a scale of -2, twice.
    let channels = [0x00, 0x00, 0x04, 0xD2, 0xFE, 0, 0x00, 0x00, 0x04, 0xD2, 0xFE, 0];
    let read = |unit| measurements(&decoded(&given_in(Input::Pdi96Msdc48_2, unit), &channels));
    assert_eq!(read(MILLIMETERS), [Some(12_340.0), Some(12.34)]);
    assert_eq!(read(MILLIMETERS_OF_MICROMETERS), [Some(0.01234), Some(12.34)]);

    // 1.5 as a floating point value.
    let float = [0x3F, 0xC0, 0, 0, 0, 0];
    let read = |unit| measurements(&decoded(&given_in(Input::Pdi48Msdcf1, unit), &float));
    assert_eq!(read(MILLIMETERS), [Some(1500.0)]);
    assert_eq!(read(MILLIMETERS_OF_MICROMETERS), [Some(0.0015)]);
}

#[test]
fn an_integer_measurement_is_the_nearest_number_to_its_decimal_value_in_the_stated_unit() {
    let highest = 2_147_482_880; // Table B.8.
    let counts = [-highest..=-highest + 500, -500..=500, 1_500..=2_000, highest - 500..=highest];
    for unit in [MILLIMETERS, MILLIMETERS_OF_MICROMETERS] {
        let sensor = given_in(Input::Pdi48Int32Int8, unit);
        for scale in -6i8..=3 {
            let power = i32::from(scale) + i32::from(unit[0].power_from_device_unit);
            for count in counts.iter().cloned().flatten() {
                let [a, b, c, d] = i32::to_be_bytes(count);
                let read = measurements(&decoded(&sensor, &[a, b, c, d, scale as u8, 0]));
                let nearest: f64 = format!("{count}e{power}").parse().unwrap();
                assert_eq!(read, [Some(nearest)], "{count} with a scale of {scale}");
            }
        }
    }
}

// -- on which side of the sensor's range a measurement lies --

/// Table B.9 as octets, per measurement: out of range (-), out of range (+), no measurement
/// data. For a floating point measurement the first of each range.
const SUBSTITUTES: [(Input, [&[u8]; 3]); 3] = [
    (Input::Pdi32Int16Int8, [&[0x80, 0x08], &[0x7F, 0xF8], &[0x7F, 0xFC]]),
    (
        Input::Pdi48Int32Int8,
        [&[0x80, 0x00, 0x00, 0x08], &[0x7F, 0xFF, 0xFF, 0xF8], &[0x7F, 0xFF, 0xFF, 0xFC]],
    ),
    (
        Input::Pdi48Msdcf1,
        [&[0xFF, 0x40, 0x00, 0x00], &[0x7F, 0x40, 0x00, 0x00], &[0x7F, 0x70, 0x00, 0x00]],
    ),
];

/// A structure's process data with these octets as its first measurement.
fn measuring(input: Input, measurement: &[u8]) -> Vec<u8> {
    let mut process_data = vec![0; input.octets()];
    process_data[..measurement.len()].copy_from_slice(measurement);
    process_data
}

#[test]
fn a_measurement_outside_the_range_raises_the_condition_of_its_side_and_no_other() {
    for (input, [below, above, nothing]) in SUBSTITUTES {
        let sensor = plain(input);
        let conditions = |measurement| out_of_range(&sensor, &measuring(input, measurement));
        assert_eq!(conditions(below), [true, false], "{input:?}");
        assert_eq!(conditions(above), [false, true], "{input:?}");
        assert_eq!(conditions(nothing), [false, false], "{input:?}");
    }
}

#[test]
fn a_measurement_within_the_range_raises_neither_condition() {
    for (input, _) in SUBSTITUTES {
        let sensor = plain(input);
        // All zero octets: the measurement 0.
        let process_data = measuring(input, &[]);
        assert_eq!(measurements(&decoded(&sensor, &process_data)), [Some(0.0)], "{input:?}");
        assert_eq!(out_of_range(&sensor, &process_data), [false, false], "{input:?}");
    }
}

#[test]
fn the_last_value_of_a_floating_point_range_is_out_of_range_on_the_same_side() {
    let sensor = plain(Input::Pdi48Msdcf1);
    let conditions = |bits: u32| out_of_range(&sensor, &measuring(Input::Pdi48Msdcf1, &bits.to_be_bytes()));
    assert_eq!(conditions(0xFF4F_FFFF), [true, false]);
    assert_eq!(conditions(0x7F4F_FFFF), [false, true]);
}

#[test]
fn each_channel_with_a_measurement_has_its_own_two_conditions_and_one_without_has_none() {
    let conditions = |input| -> Vec<&'static str> {
        let signals = plain(input).signals();
        let conditions = signals.iter().filter(|signal| signal.kind == SignalKind::Condition);
        conditions.map(|signal| signal.name).collect()
    };
    assert!(conditions(Input::Pdi8Bool2).is_empty());
    assert_eq!(conditions(Input::Pdi32Int16Int8).len(), 2);
    let two_channels = Input::Pdi96Msdc48_2;
    assert_eq!(conditions(two_channels).len(), 4);
    // The second channel's measurement alone is below the range.
    let mut process_data = vec![0; two_channels.octets()];
    process_data[6..10].copy_from_slice(SUBSTITUTES[1].1[0]);
    assert_eq!(out_of_range(&plain(two_channels), &process_data), [false, false, true, false]);
}

// -- measurement and switching, several channels --

#[test]
fn a_channels_switching_signals_are_bits_0_and_1_of_the_octet_after_its_scale() {
    let narrow = plain(Input::Pdi32Msdc32_1);
    let values = decoded(&narrow, &[0x00, 0x07, 0, 0b10]);
    assert_eq!(measurements(&values), [Some(7.0)]);
    assert_eq!(levels(&narrow, &values), [false, true]);

    let wide = plain(Input::Pdi48Msdc48_1);
    let values = decoded(&wide, &[0, 0, 0, 0x07, 0, 0b01]);
    assert_eq!(measurements(&values), [Some(7.0)]);
    assert_eq!(levels(&wide, &values), [true, false]);
}

#[test]
fn the_first_sensor_channel_is_transmitted_first() {
    let narrow = plain(Input::Pdi64Msdc32_2);
    let values = decoded(&narrow, &[0x00, 0x01, 0, 0b01, 0x00, 0x02, 0, 0b10]);
    assert_eq!(measurements(&values), [Some(1.0), Some(2.0)]);
    assert_eq!(levels(&narrow, &values), [true, false, false, true]);

    let wide = plain(Input::Pdi144Msdc48_3);
    let values = decoded(
        &wide,
        &[0, 0, 0, 1, 0, 0b00, 0, 0, 0, 2, 0, 0b01, 0, 0, 0, 3, 0, 0b11],
    );
    assert_eq!(measurements(&values), [Some(1.0), Some(2.0), Some(3.0)]);
    assert_eq!(levels(&wide, &values), [false, false, true, false, true, true]);
}

#[test]
fn a_channels_values_follow_one_another_in_the_order_of_the_signals() {
    let sensor = sensor(Input::Pdi64Msdc32_2, None, true);
    let kinds: Vec<SignalKind> = sensor.signals().iter().map(|signal| signal.kind).collect();
    let channel = [
        SignalKind::Measurement,
        SignalKind::DigitalIn,
        SignalKind::DigitalIn,
        SignalKind::DigitalIn,
        SignalKind::Condition,
        SignalKind::Condition,
    ];
    assert_eq!(kinds, [channel, channel].concat());
}

// -- uncertainty --

#[test]
fn the_option_bit_is_a_signal_only_on_a_device_with_the_uncertainty_function() {
    for input in INPUTS {
        let flags = |sensor: &ProfileSensor| {
            names(sensor).iter().filter(|name| name.starts_with("Uncertainty")).count()
        };
        assert_eq!(flags(&plain(input)), 0, "{input:?}");
        let measured = measurements(&decoded(&plain(input), &vec![0; input.octets()])).len();
        assert_eq!(flags(&sensor(input, None, true)), measured.max(1), "{input:?}");
    }
    // The bit after the switching signals: bit 1, bit 2, and bit 0 where there are none.
    let flagged = |input, process_data: &[u8]| {
        let sensor = sensor(input, None, true);
        let flag = sensor.signals().iter().position(|signal| signal.name == "Uncertainty");
        decoded(&sensor, process_data)[flag.expect("the sensor has the flag")]
    };
    assert_eq!(flagged(Input::Pdi8Bool1, &[0b10]), Value::Digital(true));
    assert_eq!(flagged(Input::Pdi8Bool2, &[0b100]), Value::Digital(true));
    assert_eq!(flagged(Input::Pdi32Int16Int8, &[0, 0, 0, 0b1]), Value::Digital(true));
    assert_eq!(flagged(Input::Pdi48Msdc48_1, &[0, 0, 0, 0, 0, 0b100]), Value::Digital(true));
    assert_eq!(flagged(Input::Pdi48Msdc48_1, &[0, 0, 0, 0, 0, 0b011]), Value::Digital(false));
    assert_eq!(flagged(Input::Pdi48Msdcf1, &[0, 0, 0, 0, 0, 0b100]), Value::Digital(true));
}

// -- control signals --

#[test]
fn a_control_signal_is_written_to_its_bit_of_the_octet_transmitted_last() {
    let encoded = |output: Output, controls: &[bool]| {
        let sensor = sensor(Input::Pdi8Bool1, Some(output), false);
        let mut values: Vec<Value> =
            sensor.signals().iter().map(|signal| signal.kind.initial()).collect();
        let sent = values.len() - controls.len();
        for (value, control) in values[sent..].iter_mut().zip(controls) {
            *value = Value::Digital(*control);
        }
        let mut process_data = vec![0xFF; output.octets()];
        sensor.encode(&values, &mut process_data);
        process_data
    };
    assert_eq!(encoded(Output::Pdo8Bool1, &[true]), [0b1]);
    assert_eq!(encoded(Output::Pdo8Bool3, &[true, false, true]), [0b101]);
    assert_eq!(encoded(Output::Pdo8Bool4, &[false, false, false, true]), [0b1000]);
    assert_eq!(encoded(Output::Pdo16Bool2, &[false, true]), [0, 0b10]);
    assert_eq!(encoded(Output::Pdo16Bool4, &[false; 4]), [0, 0]);
}

#[test]
fn a_structure_has_as_many_control_signals_as_its_name_says() {
    for output in OUTPUTS {
        let signals = sensor(Input::Pdi8Bool1, Some(output), false).signals();
        let controls = signals
            .iter()
            .filter(|signal| signal.kind == SignalKind::DigitalOut)
            .count();
        assert_eq!(controls, output.signals(), "{output:?}");
    }
}

// -- names --

#[test]
fn no_two_signals_of_a_sensor_share_a_name() {
    for input in INPUTS {
        for output in OUTPUTS {
            let sensor = sensor(input, Some(output), true);
            let mut names = names(&sensor);
            let all = names.len();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), all, "{input:?} {output:?}");
        }
    }
}

#[test]
fn a_sensor_with_several_channels_numbers_its_signals_by_channel() {
    let sent = |input| -> Vec<&'static str> {
        let sensor = plain(input);
        let no_condition = |signal: &Signal| signal.kind != SignalKind::Condition;
        sensor.signals().iter().filter(|signal| no_condition(signal)).map(|signal| signal.name).collect()
    };
    assert_eq!(sent(Input::Pdi32Msdc32_1), ["MDC", "SSC.1", "SSC.2"]);
    assert_eq!(
        sent(Input::Pdi64Msdc32_2),
        ["MDC1", "SSC1.1", "SSC1.2", "MDC2", "SSC2.1", "SSC2.2"]
    );
}

#[test]
fn each_channels_measurement_has_the_unit_stated_for_it() {
    let units = |input| -> Vec<Option<&'static str>> {
        plain(input)
            .signals()
            .iter()
            .filter(|signal| signal.kind == SignalKind::Measurement)
            .map(|signal| signal.unit)
            .collect()
    };
    assert_eq!(units(Input::Pdi32Int16Int8), [Some("mm")]);
    assert_eq!(units(Input::Pdi96Msdc32_3), [Some("mm"), Some("K"), None]);
}

// -- the simulated sensor, which places every item at its bit offset --

#[test]
fn what_a_simulated_sensor_sends_reads_back_on_every_structure() {
    for input in INPUTS {
        let sensor = sensor(input, None, true);
        let mut sim = SimProfileSensor::new(&sensor);
        for (number, channel) in sim.channels.iter_mut().enumerate() {
            channel.measured = Measured::Value(-1.25 * (number as f64 + 1.0));
            channel.switching = [number % 2 == 0, number % 2 == 1];
            channel.uncertain = number >= 2;
            channel.scale = -3;
        }
        let mut process_data = vec![0xFF; input.octets()];
        sim.exchange(Duration::ZERO, &[], &mut process_data);
        let values = decoded(&sensor, &process_data);

        let signals = sensor.signals();
        let per_channel = signals.len() / measurements(&values).len().max(1);
        for (number, measured) in measurements(&values).into_iter().enumerate() {
            assert_eq!(measured, Some(-1.25 * (number as f64 + 1.0)), "{input:?}");
            // The channel's last signals are its uncertainty flag and its two conditions.
            let conditions = signals.iter().filter(|signal| signal.kind == SignalKind::Condition);
            let conditions_per_channel = conditions.count() / measurements(&values).len();
            let flag = values[(number + 1) * per_channel - 1 - conditions_per_channel];
            assert_eq!(flag, Value::Digital(number >= 2), "{input:?} channel {number}");
        }
        let first_switch = signals
            .iter()
            .position(|signal| signal.name.starts_with("SSC"));
        if let Some(first_switch) = first_switch {
            assert_eq!(values[first_switch], Value::Digital(true), "{input:?}");
        }
    }
}

#[test]
fn a_simulated_sensors_substitute_values_read_as_no_measurement_with_the_side_it_names() {
    for input in [
        Input::Pdi32Int16Int8,
        Input::Pdi48Int32Int8,
        Input::Pdi96Msdc48_2,
        Input::Pdi80Msdcf2,
    ] {
        let sensor = plain(input);
        for measured in [Measured::BelowRange, Measured::AboveRange, Measured::Nothing] {
            let mut sim = SimProfileSensor::new(&sensor);
            sim.channels[0].measured = measured;
            let mut process_data = vec![0; input.octets()];
            sim.exchange(Duration::ZERO, &[], &mut process_data);
            assert_eq!(
                measurements(&decoded(&sensor, &process_data))[0],
                None,
                "{input:?} {measured:?}"
            );
            let sides = [measured == Measured::BelowRange, measured == Measured::AboveRange];
            assert_eq!(out_of_range(&sensor, &process_data)[..2], sides, "{input:?} {measured:?}");
        }
    }
}
