//! The combined axes a machine file states, as targets of the front end.

use ethercat_frontend::combined_axis::{AxisWithOffset, combined_axis};
use ethercat_frontend::targets::FrontTarget;
use ethercat_machine_file::Machine;
use ethercat_port::{TargetId, axis_part};
use ethercat_realtime::Config;

/// Adds the file's combined axes to `abstractions`, the front end's own targets of this machine.
/// [`run`](crate::run) does it; this is for a front end that is started without it. The
/// configuration is complete when this is called, since the front end's targets are numbered on from
/// the machine's. What is wrong with a table is a problem the configuration keeps.
pub fn add_combined_axes(file: &Machine, config: &mut Config, abstractions: &mut Vec<Box<dyn FrontTarget>>) {
    let mut combined: Vec<&str> = Vec::new();
    for stated in &file.combined_axes {
        let name = &stated.name;
        if stated.axes.len() < 2 {
            config.problem(format_args!("combined axis {name}: it takes two axes at least"));
            continue;
        }
        // The front end has no name twice, and gives a target to one other only.
        if config.targets().any(|target| target.name == *name) {
            config.problem(format_args!("combined axis {name}: a signal has that name"));
        }
        for axis in stated.axes.keys() {
            if combined.contains(&axis.as_str()) {
                config.problem(format_args!("combined axis {name}: {axis} is in another one already"));
            }
            combined.push(axis);
        }
        let unit = |axis: &String| config.targets().find(|target| target.name == *axis)?.unit.clone();
        let units: Vec<Option<String>> = stated.axes.keys().map(unit).collect();
        if units.iter().any(|unit| *unit != units[0]) {
            config.problem(format_args!("combined axis {name}: its axes are not all in one unit"));
        }
        let mut with_its_parts = |(axis, offset): (&String, &f64)| {
            let mut part = |part: &str| config.target(&format!("{axis}.{part}"));
            AxisWithOffset {
                offset: *offset,
                position: part(axis_part::POSITION),
                move_speed: part(axis_part::MOVE_SPEED),
                move_acceleration: part(axis_part::MOVE_ACCELERATION),
                axis: config.axis(axis).id(),
            }
        };
        let axes: Vec<AxisWithOffset> = stated.axes.iter().map(&mut with_its_parts).collect();
        let place = config.targets().len() + abstractions.len();
        abstractions.extend(combined_axis(name, stated.group.clone(), &axes, place as TargetId));
    }
}
