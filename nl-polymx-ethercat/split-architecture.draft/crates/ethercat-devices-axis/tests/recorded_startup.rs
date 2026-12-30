//! The start-up of each drive as the machine's drives answered it, asked again of the simulated
//! ones. The recorded text is the only source: no code of the drivers or of the simulated drives
//! reads or lays out these bytes.

use ethercat_devices_axis::ecomodul::SimEcomodul;
use ethercat_devices_axis::ix7nh::SimIx7nh;
use ethercat_realtime::SimDevice;
use std::collections::BTreeSet;

fn bytes(hex: &str) -> Vec<u8> {
    let pairs = hex.as_bytes().chunks(2);
    pairs.map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap()).collect()
}

/// Every recorded line the simulated drive answers in another way, with its answer. Of an object
/// this start-up only reads, which holds what that one drive was set to, only the width counts.
fn answered_otherwise(mut drive: impl SimDevice, recorded: &str) -> Vec<String> {
    drive.enter_pre_op();
    let mut others = Vec::new();
    let mut written = BTreeSet::new();
    for line in recorded.lines() {
        let (asked, answer) = line.split_once(" -> ").unwrap();
        let words: Vec<&str> = asked.split(' ').collect();
        let number = |word: &str| u16::from_str_radix(word, 16).unwrap();
        let (index, sub) = (number(words[1]), number(words[2]) as u8);
        let given = match words[0] {
            "sdo-read" => drive.sdo_read(index, sub),
            "sdo-write" => drive.sdo_write(index, sub, &bytes(words[3])).map(|()| Vec::new()),
            other => panic!("{other} is no request"),
        };
        let expected = match answer.split_once(' ') {
            Some(("abort", code)) => Err(u32::from_str_radix(code, 16).unwrap()),
            Some(("ok", data)) => Ok(bytes(data)),
            _ => Ok(Vec::new()),
        };
        if words[0] == "sdo-write" {
            written.insert((index, sub));
        }
        let widths = |answer: &Result<Vec<u8>, u32>| answer.as_ref().map(Vec::len).map_err(|abort| *abort);
        let same = match written.contains(&(index, sub)) {
            true => given == expected,
            false => widths(&given) == widths(&expected),
        };
        if !same {
            others.push(format!("{line}, simulated: {given:02x?}"));
        }
    }
    others
}

#[test]
fn the_simulated_ix7nh_answers_the_start_up_as_the_machines_drive_did() {
    let others = answered_otherwise(SimIx7nh::new(), include_str!("recorded/ix7nh.txt"));
    assert!(others.is_empty(), "{others:#?}");
}

#[test]
fn the_simulated_ecomodul_answers_the_start_up_as_the_machines_drive_did() {
    let mut drive = SimEcomodul::new();
    drive.set_node_ids([1, 2]);
    let others = answered_otherwise(drive, include_str!("recorded/ecomodul.txt"));
    assert!(others.is_empty(), "{others:#?}");
}
