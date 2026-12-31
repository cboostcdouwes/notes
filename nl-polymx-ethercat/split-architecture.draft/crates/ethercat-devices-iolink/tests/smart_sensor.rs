//! The Smart Sensor Profile's process data structures, octet by octet. The octets in these
//! tests are written out from the profile's annex C and tables B.8 and B.9.

use ethercat_devices_iolink::smart_sensor::{
    Input, Measured, MeasurementUnit, Output, ProfileSensor, SimProfileSensor,
};
use ethercat_devices_iolink::{IoLinkSensor, Signal, SignalContent, SimIoLinkSensor, pd_octets, put_number_at};
use ethercat_port::Value;
use rstest::rstest;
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
        sent_scale: 0,
        own_numbers: &[],
    }
}

fn plain(input: Input) -> ProfileSensor {
    sensor(input, None, false)
}

fn signals(sensor: &ProfileSensor) -> Vec<Signal> {
    sensor.table().signals
}

/// What the sensor's signals read after this input process data; of a control signal what it
/// holds before it was sent.
fn decoded(sensor: &ProfileSensor, process_data: &[u8]) -> Vec<Value> {
    let contents = signals(sensor).into_iter().map(|signal| signal.content);
    contents.map(|content| content.read(process_data).unwrap_or(content.initial())).collect()
}

fn is_condition(signal: &Signal) -> bool {
    matches!(signal.content, SignalContent::BelowRange(_) | SignalContent::AboveRange(_))
}

fn is_level(signal: &Signal) -> bool {
    matches!(signal.content, SignalContent::Level(_))
}

fn is_measurement(signal: &Signal) -> bool {
    matches!(signal.content, SignalContent::Measured(_))
}

fn is_control(signal: &Signal) -> bool {
    matches!(signal.content, SignalContent::Control(_))
}

fn measurements(values: &[Value]) -> Vec<Option<f64>> {
    values
        .iter()
        .filter_map(|value| match value {
            Value::Float(measurement) => Some(*measurement),
            _ => None,
        })
        .collect()
}

/// The values of those of a sensor's signals.
fn values_of(sensor: &ProfileSensor, these: fn(&Signal) -> bool, values: &[Value]) -> Vec<bool> {
    let signals = signals(sensor);
    let these = signals.iter().zip(values).filter(|(signal, _)| these(signal));
    these.map(|(_, value)| *value == Value::Boolean(true)).collect()
}

/// The levels a sensor sends that are no conditions: switching signals and uncertainty flags.
fn levels(sensor: &ProfileSensor, values: &[Value]) -> Vec<bool> {
    values_of(sensor, is_level, values)
}

/// For each sensor channel: whether its measurement lies below the sensor's range, and whether
/// above it.
fn out_of_range(sensor: &ProfileSensor, process_data: &[u8]) -> Vec<bool> {
    values_of(sensor, is_condition, &decoded(sensor, process_data))
}

fn names(sensor: &ProfileSensor) -> Vec<&'static str> {
    signals(sensor).iter().map(|signal| signal.name).collect()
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
        let settings = plain(input).table().settings;
        assert_eq!(pd_octets(settings.pd_in_length), input.octets(), "{input:?}");
        assert_eq!(pd_octets(settings.pd_out_length), 0, "{input:?}");
    }
    for output in OUTPUTS {
        let settings = sensor(Input::Pdi8Bool1, Some(output), false).table().settings;
        assert_eq!(pd_octets(settings.pd_out_length), output.octets(), "{output:?}");
    }
}

// -- switching signals --

#[test]
fn a_switching_signal_is_bit_0_of_its_octet() {
    let sensor = plain(Input::Pdi8Bool1);
    assert_eq!(decoded(&sensor, &[0b01]), [Value::Boolean(true)]);
    assert_eq!(decoded(&sensor, &[0b10]), [Value::Boolean(false)]);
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
    assert_eq!(measurements(&decoded(&sensor, &[0x00, 0x01, 0x00, 0x02, 0, 0])), [Some(65538.0)]);
    assert_eq!(measurements(&decoded(&sensor, &[0xFF, 0xFF, 0xFF, 0xFE, 0, 0])), [Some(-2.0)]);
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

// -- the unit a measurement is given in --

/// A sensor whose first channel measures in another unit than it is given in.
fn given_in(input: Input, units: &'static [MeasurementUnit]) -> ProfileSensor {
    ProfileSensor { units, ..plain(input) }
}

/// From a device that measures in meters.
const MILLIMETERS: &[MeasurementUnit] = &[MeasurementUnit { name: "mm", power_from_device_unit: 3 }];
/// From a device that measures in micrometers.
const MILLIMETERS_OF_MICROMETERS: &[MeasurementUnit] = &[MeasurementUnit { name: "mm", power_from_device_unit: -3 }];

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

// -- the limits of a measurement, and the values beyond them --

const INT16: Input = Input::Pdi32Int16Int8;
const INT32: Input = Input::Pdi48Int32Int8;
const FLOAT32: Input = Input::Pdi48Msdcf1;

/// The limits of table B.8 are the last values that read; the substitute values of table B.9 tell
/// the side, of a floating point measurement each a range from its first to its last value.
#[rstest]
#[case::int16_zero(INT16, &[0x00, 0x00], Measured::Value(0.0))]
#[case::int16_lower_limit(INT16, &[0x83, 0x00], Measured::Value(-32_000.0))]
#[case::int16_upper_limit(INT16, &[0x7D, 0x00], Measured::Value(32_000.0))]
#[case::int16_beyond_the_lower_limit(INT16, &[0x82, 0xFF], Measured::Nothing)]
#[case::int16_beyond_the_upper_limit(INT16, &[0x7D, 0x01], Measured::Nothing)]
#[case::int16_below_range(INT16, &[0x80, 0x08], Measured::BelowRange)]
#[case::int16_above_range(INT16, &[0x7F, 0xF8], Measured::AboveRange)]
#[case::int16_no_data(INT16, &[0x7F, 0xFC], Measured::Nothing)]
#[case::int32_zero(INT32, &[0x00, 0x00, 0x00, 0x00], Measured::Value(0.0))]
#[case::int32_lower_limit(INT32, &[0x80, 0x00, 0x03, 0x00], Measured::Value(-2_147_482_880.0))]
#[case::int32_upper_limit(INT32, &[0x7F, 0xFF, 0xFD, 0x00], Measured::Value(2_147_482_880.0))]
#[case::int32_beyond_the_lower_limit(INT32, &[0x80, 0x00, 0x02, 0xFF], Measured::Nothing)]
#[case::int32_beyond_the_upper_limit(INT32, &[0x7F, 0xFF, 0xFD, 0x01], Measured::Nothing)]
#[case::int32_below_range(INT32, &[0x80, 0x00, 0x00, 0x08], Measured::BelowRange)]
#[case::int32_above_range(INT32, &[0x7F, 0xFF, 0xFF, 0xF8], Measured::AboveRange)]
#[case::int32_no_data(INT32, &[0x7F, 0xFF, 0xFF, 0xFC], Measured::Nothing)]
#[case::float32_zero(FLOAT32, &[0x00, 0x00, 0x00, 0x00], Measured::Value(0.0))]
#[case::float32_lower_limit(FLOAT32, &[0xFF, 0x00, 0x00, 0x00], Measured::Value(-2f64.powi(127)))]
#[case::float32_upper_limit(FLOAT32, &[0x7F, 0x00, 0x00, 0x00], Measured::Value(2f64.powi(127)))]
#[case::float32_first_below_range(FLOAT32, &[0xFF, 0x40, 0x00, 0x00], Measured::BelowRange)]
#[case::float32_last_below_range(FLOAT32, &[0xFF, 0x4F, 0xFF, 0xFF], Measured::BelowRange)]
#[case::float32_first_above_range(FLOAT32, &[0x7F, 0x40, 0x00, 0x00], Measured::AboveRange)]
#[case::float32_last_above_range(FLOAT32, &[0x7F, 0x4F, 0xFF, 0xFF], Measured::AboveRange)]
#[case::float32_first_no_data(FLOAT32, &[0x7F, 0x70, 0x00, 0x00], Measured::Nothing)]
#[case::float32_last_no_data(FLOAT32, &[0x7F, 0x7F, 0xFF, 0xFF], Measured::Nothing)]
#[case::float32_infinity(FLOAT32, &[0x7F, 0x80, 0x00, 0x00], Measured::Nothing)]
#[case::float32_not_a_number(FLOAT32, &[0x7F, 0xC0, 0x00, 0x00], Measured::Nothing)]
fn a_measurement_reads_up_to_its_limits_and_beyond_them_as_none_with_the_side_it_is_out_of_range(
    #[case] input: Input,
    #[case] octets: &[u8],
    #[case] measured: Measured,
) {
    let sensor = plain(input);
    let mut process_data = vec![0; input.octets()];
    process_data[..octets.len()].copy_from_slice(octets);
    let value = match measured {
        Measured::Value(value) => Some(value),
        _ => None,
    };
    assert_eq!(measurements(&decoded(&sensor, &process_data)), [value]);
    let sides = [measured == Measured::BelowRange, measured == Measured::AboveRange];
    assert_eq!(out_of_range(&sensor, &process_data), sides, "below and above the range");
}

#[test]
fn each_channel_with_a_measurement_has_its_own_two_conditions_and_one_without_has_none() {
    let conditions = |input| -> Vec<&'static str> {
        let signals = signals(&plain(input));
        let conditions = signals.iter().filter(|signal| is_condition(signal));
        conditions.map(|signal| signal.name).collect()
    };
    assert!(conditions(Input::Pdi8Bool2).is_empty());
    assert_eq!(conditions(Input::Pdi32Int16Int8).len(), 2);
    let two_channels = Input::Pdi96Msdc48_2;
    assert_eq!(conditions(two_channels).len(), 4);
    // The second channel's measurement alone is below the range.
    let mut process_data = vec![0; two_channels.octets()];
    process_data[6..10].copy_from_slice(&[0x80, 0x00, 0x00, 0x08]);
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
    let values = decoded(&wide, &[0, 0, 0, 1, 0, 0b00, 0, 0, 0, 2, 0, 0b01, 0, 0, 0, 3, 0, 0b11]);
    assert_eq!(measurements(&values), [Some(1.0), Some(2.0), Some(3.0)]);
    assert_eq!(levels(&wide, &values), [false, false, true, false, true, true]);
}

#[test]
fn a_channels_values_follow_one_another_in_the_order_of_the_signals() {
    let sensor = sensor(Input::Pdi64Msdc32_2, None, true);
    let signals = signals(&sensor);
    let channel = [is_measurement, is_level, is_level, is_level, is_condition, is_condition];
    assert_eq!(signals.len(), 2 * channel.len());
    assert!(signals.iter().zip(channel.iter().cycle()).all(|(signal, is_that)| is_that(signal)), "{signals:?}");
}

// -- uncertainty --

#[test]
fn the_option_bit_is_a_signal_only_on_a_device_with_the_uncertainty_function() {
    for input in INPUTS {
        let flags =
            |sensor: &ProfileSensor| names(sensor).iter().filter(|name| name.starts_with("Uncertainty")).count();
        assert_eq!(flags(&plain(input)), 0, "{input:?}");
        let measured = measurements(&decoded(&plain(input), &vec![0; input.octets()])).len();
        assert_eq!(flags(&sensor(input, None, true)), measured.max(1), "{input:?}");
    }
    // The bit after the switching signals: bit 1, bit 2, and bit 0 where there are none.
    let flagged = |input, process_data: &[u8]| {
        let sensor = sensor(input, None, true);
        let flag = signals(&sensor).iter().position(|signal| signal.name == "Uncertainty");
        decoded(&sensor, process_data)[flag.expect("the sensor has the flag")]
    };
    assert_eq!(flagged(Input::Pdi8Bool1, &[0b10]), Value::Boolean(true));
    assert_eq!(flagged(Input::Pdi8Bool2, &[0b100]), Value::Boolean(true));
    assert_eq!(flagged(Input::Pdi32Int16Int8, &[0, 0, 0, 0b1]), Value::Boolean(true));
    assert_eq!(flagged(Input::Pdi48Msdc48_1, &[0, 0, 0, 0, 0, 0b100]), Value::Boolean(true));
    assert_eq!(flagged(Input::Pdi48Msdc48_1, &[0, 0, 0, 0, 0, 0b011]), Value::Boolean(false));
    assert_eq!(flagged(Input::Pdi48Msdcf1, &[0, 0, 0, 0, 0, 0b100]), Value::Boolean(true));
}

// -- control signals --

#[test]
fn a_control_signal_is_written_to_its_bit_of_the_octet_transmitted_last() {
    let encoded = |output: Output, controls: &[bool]| {
        let sensor = sensor(Input::Pdi8Bool1, Some(output), false);
        let mut process_data = vec![0; output.octets()];
        let signals = signals(&sensor);
        for (signal, level) in signals.iter().filter(|signal| is_control(signal)).zip(controls) {
            let SignalContent::Control(place) = signal.content else { unreachable!() };
            put_number_at(place, &mut process_data, (*level).into());
        }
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
        let signals = signals(&sensor(Input::Pdi8Bool1, Some(output), false));
        let controls = signals.iter().filter(|signal| is_control(signal)).count();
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
        signals(&sensor).iter().filter(|signal| !is_condition(signal)).map(|signal| signal.name).collect()
    };
    assert_eq!(sent(Input::Pdi32Msdc32_1), ["MDC", "SSC.1", "SSC.2"]);
    assert_eq!(sent(Input::Pdi64Msdc32_2), ["MDC1", "SSC1.1", "SSC1.2", "MDC2", "SSC2.1", "SSC2.2"]);
}

#[test]
fn each_channels_measurement_has_the_unit_stated_for_it() {
    let units = |input| -> Vec<Option<&'static str>> {
        signals(&plain(input)).iter().filter(|signal| is_measurement(signal)).map(|signal| signal.unit).collect()
    };
    assert_eq!(units(Input::Pdi32Int16Int8), [Some("mm")]);
    assert_eq!(units(Input::Pdi96Msdc32_3), [Some("mm"), Some("K"), None]);
}

// -- every structure as a whole, as the driver reads it and as the simulated sensor sends it --

/// What a sensor channel of [`WHOLE`] has, by channel: the measurement, the switching signals and
/// the uncertainty flag. A structure without one of them leaves it out.
const CHANNELS_OF_WHOLE: [(f64, [bool; 2], bool); 4] = [
    (-1.25, [true, false], false),
    (2.5, [false, true], true),
    (-3.75, [true, true], false),
    (5.0, [false, false], true),
];

/// Every structure with its octets for [`CHANNELS_OF_WHOLE`]. An integer is a count of ten to the
/// power of -3, whose octet is 0xFD: -1250 is 0xFB1E, 2500 is 0x09C4, -3750 is 0xF15A and 5000
/// is 0x1388. The floating point values are 0xBFA00000, 0x40200000, 0xC0700000 and 0x40A00000.
///
/// The driver and the simulated sensor take the places from one description of the structures:
/// these octets, written by hand from annex C, are what tells a mistake in it.
#[rustfmt::skip]
const WHOLE: [(Input, &[u8]); 16] = [
    (Input::Pdi8Bool1, &[0b01]),
    (Input::Pdi8Bool2, &[0b001]),
    (Input::Pdi32Int16Int8, &[0xFB, 0x1E, 0xFD, 0b0]),
    (Input::Pdi48Int32Int8, &[0xFF, 0xFF, 0xFB, 0x1E, 0xFD, 0b0]),
    (Input::Pdi32Msdc32_1, &[0xFB, 0x1E, 0xFD, 0b001]),
    (Input::Pdi64Msdc32_2, &[0xFB, 0x1E, 0xFD, 0b001, 0x09, 0xC4, 0xFD, 0b110]),
    (Input::Pdi96Msdc32_3, &[0xFB, 0x1E, 0xFD, 0b001, 0x09, 0xC4, 0xFD, 0b110, 0xF1, 0x5A, 0xFD, 0b011]),
    (Input::Pdi128Msdc32_4, &[
        0xFB, 0x1E, 0xFD, 0b001, 0x09, 0xC4, 0xFD, 0b110, 0xF1, 0x5A, 0xFD, 0b011, 0x13, 0x88, 0xFD, 0b100,
    ]),
    (Input::Pdi48Msdc48_1, &[0xFF, 0xFF, 0xFB, 0x1E, 0xFD, 0b001]),
    (Input::Pdi96Msdc48_2, &[0xFF, 0xFF, 0xFB, 0x1E, 0xFD, 0b001, 0x00, 0x00, 0x09, 0xC4, 0xFD, 0b110]),
    (Input::Pdi144Msdc48_3, &[
        0xFF, 0xFF, 0xFB, 0x1E, 0xFD, 0b001, 0x00, 0x00, 0x09, 0xC4, 0xFD, 0b110,
        0xFF, 0xFF, 0xF1, 0x5A, 0xFD, 0b011,
    ]),
    (Input::Pdi192Msdc48_4, &[
        0xFF, 0xFF, 0xFB, 0x1E, 0xFD, 0b001, 0x00, 0x00, 0x09, 0xC4, 0xFD, 0b110,
        0xFF, 0xFF, 0xF1, 0x5A, 0xFD, 0b011, 0x00, 0x00, 0x13, 0x88, 0xFD, 0b100,
    ]),
    // The flags: the switching signals of every channel from bit 0 on, then the option bits.
    (Input::Pdi48Msdcf1, &[0xBF, 0xA0, 0x00, 0x00, 0x00, 0b0_01]),
    (Input::Pdi80Msdcf2, &[0xBF, 0xA0, 0x00, 0x00, 0x40, 0x20, 0x00, 0x00, 0x00, 0b10_10_01]),
    (Input::Pdi112Msdcf3, &[
        0xBF, 0xA0, 0x00, 0x00, 0x40, 0x20, 0x00, 0x00, 0xC0, 0x70, 0x00, 0x00, 0x00, 0b10_11_10_01,
    ]),
    (Input::Pdi144Msdcf4, &[
        0xBF, 0xA0, 0x00, 0x00, 0x40, 0x20, 0x00, 0x00, 0xC0, 0x70, 0x00, 0x00, 0x40, 0xA0, 0x00, 0x00,
        0b1010, 0b00_11_10_01,
    ]),
];

#[test]
fn the_octets_of_every_structure_are_what_the_driver_reads_and_what_the_simulated_sensor_sends() {
    for (input, octets) in WHOLE {
        let sensor = sensor(input, None, true);
        let values = decoded(&sensor, octets);
        let channels = measurements(&values).len();
        let measured = CHANNELS_OF_WHOLE.map(|(measured, ..)| Some(measured));
        assert_eq!(measurements(&values), measured[..channels], "{input:?}");
        let names = names(&sensor);
        let switches = names.iter().filter(|name| name.starts_with("SSC")).count() / channels.max(1);
        let of_channel = |(_, switching, uncertain): (f64, [bool; 2], bool)| {
            switching.into_iter().take(switches).chain([uncertain]).collect::<Vec<_>>()
        };
        let expected: Vec<bool> = CHANNELS_OF_WHOLE.into_iter().take(channels.max(1)).flat_map(of_channel).collect();
        assert_eq!(levels(&sensor, &values), expected, "{input:?}");

        let mut sim = SimProfileSensor::new(&ProfileSensor { sent_scale: -3, ..sensor });
        for (channel, (measured, switching, uncertain)) in sim.channels.iter_mut().zip(CHANNELS_OF_WHOLE) {
            (channel.measured, channel.switching, channel.uncertain) =
                (Measured::Value(measured), switching, uncertain);
        }
        assert_eq!(sent(&mut sim, &[]), octets, "{input:?}");
    }
}

/// What the simulated sensor sends in an exchange that carries it these outputs.
fn sent(sim: &mut SimProfileSensor, outputs: &[u8]) -> Vec<u8> {
    let mut process_data = vec![0xFF; sim.process_data_bytes()];
    sim.exchange(Duration::ZERO, outputs, &mut process_data);
    process_data
}

/// A set control signal switches its sensor channel off (B.7.2). The channel then sends no
/// measurement data (table B.9) and its switching signals off; its scale and its uncertainty flag
/// stay.
#[test]
fn a_simulated_sensor_switches_the_channel_off_whose_control_signal_is_set_until_it_is_cleared() {
    let sensor = sensor(Input::Pdi64Msdc32_2, Some(Output::Pdo16Bool2), true);
    let mut sim = SimProfileSensor::new(&sensor);
    for channel in &mut sim.channels {
        (channel.measured, channel.switching, channel.uncertain) = (Measured::Value(1.0), [true; 2], true);
    }
    let on = [0x00, 0x01, 0x00, 0b111];
    let off = [0x7F, 0xFC, 0x00, 0b100];
    // The last is an exchange without valid output process data.
    let exchanges: [(&[u8], [[u8; 4]; 2]); 6] = [
        (&[0, 0b00], [on, on]),
        (&[0, 0b01], [off, on]),
        (&[0, 0b10], [on, off]),
        (&[0, 0b11], [off, off]),
        (&[], [off, off]),
        (&[0, 0b00], [on, on]),
    ];
    for (outputs, channels) in exchanges {
        assert_eq!(sent(&mut sim, outputs), channels.concat(), "{outputs:?}");
    }
}

/// The last control signal is for every channel after it as well.
#[test]
fn a_simulated_sensor_with_fewer_control_signals_than_channels_switches_the_rest_with_the_last() {
    let mut sim = SimProfileSensor::new(&sensor(Input::Pdi96Msdc32_3, Some(Output::Pdo8Bool2), false));
    sent(&mut sim, &[0b10]);
    assert_eq!([0, 1, 2].map(|channel| sim.disabled(channel)), [false, true, true]);
}

#[test]
fn a_simulated_sensors_substitute_values_read_as_no_measurement_with_the_side_it_names() {
    for input in [Input::Pdi32Int16Int8, Input::Pdi48Int32Int8, Input::Pdi96Msdc48_2, Input::Pdi80Msdcf2] {
        let sensor = plain(input);
        for measured in [Measured::BelowRange, Measured::AboveRange, Measured::Nothing] {
            let mut sim = SimProfileSensor::new(&sensor);
            sim.channels[0].measured = measured;
            let mut process_data = vec![0; input.octets()];
            sim.exchange(Duration::ZERO, &[], &mut process_data);
            assert_eq!(measurements(&decoded(&sensor, &process_data))[0], None, "{input:?} {measured:?}");
            let sides = [measured == Measured::BelowRange, measured == Measured::AboveRange];
            assert_eq!(out_of_range(&sensor, &process_data)[..2], sides, "{input:?} {measured:?}");
        }
    }
}
