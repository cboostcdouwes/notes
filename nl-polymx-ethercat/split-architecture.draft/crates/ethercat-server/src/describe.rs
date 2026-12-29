//! `--describe`: the machine as clients are told of it, written as a Markdown document for
//! whoever writes a client. It is one more way to print the description the interface serves,
//! put together without a ring; what a function block does and how the machine is built is
//! not in the description, and so not here.

use crate::RunError;
use crate::running::described_without_a_ring;
use ethercat_frontend::DescribedMachine;
use ethercat_frontend::targets::FrontTarget;
use ethercat_machine_file::Machine;
use ethercat_port::{Limits, TargetId, TargetInfo, TargetKind};
use ethercat_realtime::Config;
use std::fmt::Write;

/// Writes the description of the machine with this configuration to standard output.
pub(crate) fn write(
    config: Config,
    file: &Machine,
    abstractions: &[Box<dyn FrontTarget>],
) -> Result<(), RunError> {
    print!("{}", markdown(&described_without_a_ring(config, file, abstractions)?));
    Ok(())
}

/// What a target is to a client.
fn kind(of: TargetKind) -> &'static str {
    match of {
        TargetKind::DigitalIn => "level, read",
        TargetKind::DigitalOut => "level, written",
        TargetKind::Axis => "axis",
        TargetKind::Measurement => "measurement (a value with decimals, read)",
        TargetKind::SafetyBlock => "safety block",
        TargetKind::NumberIn => "whole number, read",
        TargetKind::NumberOut => "whole number, written",
        TargetKind::DecimalOut => "value with decimals, written",
        _ => "of a kind this document has no word for",
    }
}

/// A bound with as many decimals as it has, three at most.
fn bound(of: f64) -> f64 {
    (of * 1000.0).round() / 1000.0
}

fn bounds(limits: Limits) -> String {
    match (limits.min.map(bound), limits.max.map(bound)) {
        (Some(min), Some(max)) => format!("{min} to {max}"),
        (Some(min), None) => format!("from {min}"),
        (None, Some(max)) => format!("up to {max}"),
        (None, None) => "not bounded".to_owned(),
    }
}

/// The table row of one target.
fn row(target: &TargetInfo) -> String {
    let limits: Vec<String> = (target.limits.iter())
        .map(|(quantity, limits)| format!("{} {}", format!("{quantity:?}").to_lowercase(), bounds(*limits)))
        .collect();
    let features: Vec<String> = target.features.iter().map(|feature| format!("{feature:?}").to_lowercase()).collect();
    format!(
        "| `{}` | {} | {} | {} | {} |",
        target.name,
        kind(target.kind),
        target.unit.as_deref().unwrap_or_default(),
        limits.join("; "),
        features.join(", ")
    )
}

/// The document: the targets by the group they are shown in, in the order the groups first
/// appear, then the function blocks in the order they run, each with its signals.
pub(crate) fn markdown(machine: &DescribedMachine) -> String {
    let description = machine.description();
    let targets = || description.targets.iter().enumerate();
    let group_of = |place: usize| machine.display_group(place as TargetId);
    let mut groups: Vec<Option<&str>> = Vec::new();
    for (place, _) in targets() {
        if !groups.contains(&group_of(place)) {
            groups.push(group_of(place));
        }
    }
    let mut out = String::new();
    // Writing to a string does not fail.
    let _ = writeln!(out, "# {}\n", description.machine);
    let _ = writeln!(out, "The cycle's period is {} us.\n", description.period.as_micros());
    let _ = writeln!(out, "## Targets");
    for group in groups {
        let _ = writeln!(out, "\n### {}\n", group.unwrap_or("In no group"));
        let _ = writeln!(out, "| Target | Kind | Unit | Limits | Features |\n|---|---|---|---|---|");
        for (_, target) in targets().filter(|(place, _)| group_of(*place) == group) {
            let _ = writeln!(out, "{}", row(target));
        }
    }
    let _ = writeln!(out, "\n## Function blocks\n");
    for block in &description.functions {
        let its_signal = |target: &&TargetInfo| description.function_block_of(target) == Some(block);
        let signals: Vec<String> =
            description.targets.iter().filter(its_signal).map(|signal| format!("`{}`", signal.name)).collect();
        let _ = match signals.is_empty() {
            true => writeln!(out, "- `{}`", block.name),
            false => writeln!(out, "- `{}`, with the signals {}", block.name, signals.join(", ")),
        };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ethercat_port::{Description, FunctionInfo, Origin, Quantity};
    use std::time::Duration;

    fn target(name: &str, kind: TargetKind) -> TargetInfo {
        TargetInfo {
            name: name.into(),
            kind,
            origin: Origin::Wired,
            device: None,
            features: vec![],
            limits: vec![],
            unit: None,
            fault_codes: &[],
            part_of: None,
        }
    }

    /// A machine with a guard block and its bypass, a valve in a group, and a lamp in none.
    fn described() -> DescribedMachine {
        let mut valve = target("Valve", TargetKind::NumberOut);
        valve.limits = vec![(Quantity::Value, Limits::between(0, 40))];
        valve.unit = Some("bar".into());
        let description = Description {
            machine: "press".into(),
            boot_id: 0,
            fingerprint: 0,
            period: Duration::from_millis(1),
            targets: vec![valve, target("Lamp", TargetKind::DigitalOut), target("Guard.bypass", TargetKind::DigitalOut)],
            devices: vec![],
            functions: vec![FunctionInfo { name: "Guard".into() }, FunctionInfo { name: "Interlock".into() }],
            ring_mismatches: vec![],
        };
        let grouped = [("Valve".to_owned(), "Pneumatics".to_owned())];
        ethercat_frontend::described(&description, &[]).unwrap().with_display_groups(&grouped)
    }

    /// The lines of the document from the heading `heading` to the next heading.
    fn under(document: &str, heading: &str) -> Vec<String> {
        let after = document.lines().skip_while(|line| *line != heading).skip(1);
        after.take_while(|line| !line.starts_with('#')).map(str::to_owned).collect()
    }

    fn row_of<'a>(lines: &'a [String], target: &str) -> Option<&'a String> {
        lines.iter().find(|line| line.starts_with(&format!("| `{target}` |")))
    }

    #[test]
    fn a_target_is_listed_under_the_group_it_is_shown_in_with_its_unit_and_its_limits() {
        let document = markdown(&described());
        let pneumatics = under(&document, "### Pneumatics");
        let valve = row_of(&pneumatics, "Valve").expect("the valve is in its group");
        assert!(valve.contains("bar") && valve.contains("0 to 40"), "{valve}");
        assert!(row_of(&pneumatics, "Lamp").is_none());
        assert!(row_of(&under(&document, "### In no group"), "Lamp").is_some());
        assert!(row_of(&under(&document, "### Guard"), "Guard.bypass").is_some());
    }

    #[test]
    fn every_function_block_is_listed_in_the_order_they_run_with_the_signals_it_has() {
        let blocks = under(&markdown(&described()), "## Function blocks");
        let listed: Vec<&String> = blocks.iter().filter(|line| !line.is_empty()).collect();
        assert_eq!(listed.len(), 2, "{listed:?}");
        assert!(listed[0].contains("`Guard`") && listed[0].contains("`Guard.bypass`"), "{}", listed[0]);
        assert!(listed[1].contains("`Interlock`") && !listed[1].contains("bypass"), "{}", listed[1]);
    }

    #[test]
    fn every_kind_of_target_the_port_has_is_told_in_words_of_its_own() {
        let words: Vec<&str> = TargetKind::ALL.iter().map(|of| kind(*of)).collect();
        for (place, word) in words.iter().enumerate() {
            assert!(!words[..place].contains(word), "{word}");
        }
    }
}
