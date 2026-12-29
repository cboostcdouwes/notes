//! The ILR1040's second model, which reads the sensor's six octets as the Smart Sensor Profile's
//! structure of one channel with a 32-bit measurement, beside the model ported from 0.0.5.

use ethercat_devices_iolink::{
    Ilr1040, Ilr1040ByProfile, IoLinkSensor, SignalKind, SimulatedSensor, pd_octets,
};
use ethercat_port::Value;
use std::time::Duration;

fn decoded(sensor: &impl IoLinkSensor, process_data: &[u8]) -> Vec<Value> {
    let mut values: Vec<Value> = sensor.signals().iter().map(|signal| signal.kind.initial()).collect();
    sensor.decode(process_data, &mut values);
    values
}

/// The sensor's six octets: a count, the scale octet, the octet of flags.
fn sent(count: i32, scale: i8, flags: u8) -> Vec<u8> {
    let mut octets = count.to_be_bytes().to_vec();
    octets.extend([scale as u8, flags]);
    octets
}

fn kinds(sensor: &impl IoLinkSensor) -> Vec<SignalKind> {
    sensor.signals().iter().map(|signal| signal.kind).collect()
}

#[test]
fn both_models_tell_the_master_the_same_about_the_port() {
    assert_eq!(Ilr1040ByProfile.settings(), Ilr1040.settings());
    assert_ne!(Ilr1040ByProfile.model(), Ilr1040.model());
}

#[test]
fn the_profile_model_is_a_measurement_with_two_switching_signals_and_the_two_range_conditions() {
    use SignalKind::{Condition, DigitalIn, Measurement};
    assert_eq!(kinds(&Ilr1040ByProfile), [Measurement, DigitalIn, DigitalIn, Condition, Condition]);
}

#[test]
fn the_profile_model_reads_the_count_the_other_model_reads_times_ten_to_the_power_of_the_scale_octet() {
    let (count, scale) = (123_456, -3);
    let octets = sent(count, scale, 0);
    assert_eq!(decoded(&Ilr1040, &octets)[0], Value::Measurement(Some(f64::from(count))));
    let by_profile = f64::from(count) / 10f64.powi(i32::from(-scale));
    assert_eq!(decoded(&Ilr1040ByProfile, &octets)[0], Value::Measurement(Some(by_profile)));
}

#[test]
fn the_two_lowest_bits_of_the_last_octet_are_the_profile_models_switching_signals() {
    for flags in 0..4u8 {
        let values = decoded(&Ilr1040ByProfile, &sent(0, 0, flags));
        let switching = [Value::Digital(flags & 1 != 0), Value::Digital(flags & 2 != 0)];
        assert_eq!(values[1..3], switching, "{flags:#04b}");
    }
}

#[test]
fn a_value_the_profile_sends_for_out_of_range_is_a_condition_of_the_profile_model_and_a_distance_of_the_other() {
    // Table B.9: the 32-bit values for a measurement below and above the detection range.
    for (count, below, above) in [(-2_147_483_640, true, false), (2_147_483_640, false, true)] {
        let octets = sent(count, 0, 0);
        let by_profile = decoded(&Ilr1040ByProfile, &octets);
        assert_eq!(by_profile[0], Value::Measurement(None), "{count}");
        assert_eq!(by_profile[3..], [Value::Digital(below), Value::Digital(above)], "{count}");
        assert_eq!(decoded(&Ilr1040, &octets)[0], Value::Measurement(Some(f64::from(count))));
    }
}

#[test]
fn the_profile_models_simulated_sensor_is_an_ilr1040_to_the_master() {
    let settings = Ilr1040.settings();
    let mut simulated = Ilr1040ByProfile.simulated();
    assert_eq!(simulated.identity(), (settings.device_id, settings.vendor_id));
    assert_eq!(simulated.process_data_bytes(), pd_octets(settings.pd_in_length));

    let mut octets = vec![0xFF; simulated.process_data_bytes()];
    simulated.exchange(Duration::from_millis(1), &[], &mut octets);
    assert_eq!(decoded(&Ilr1040ByProfile, &octets)[0], Value::Measurement(Some(0.0)));
}
