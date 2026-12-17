//! Gives the program started next the capabilities an EtherCAT master needs, without root.
//!
//! The launcher's own file carries the capabilities (`setcap`). [`raise`] makes them ambient:
//! the kernel then hands them to the program the process executes next, whatever file that is.

use std::io;

/// A capability the launched program receives.
pub struct Capability {
    /// As `setcap` and `capsh` spell it.
    pub name: &'static str,
    /// Its bit, `CAP_*` in `linux/capability.h`.
    pub number: u32,
}

pub const CAPABILITIES: [Capability; 3] = [
    // Opening the raw socket on the EtherCAT interface.
    Capability { name: "cap_net_raw", number: 13 },
    // `mlockall`.
    Capability { name: "cap_ipc_lock", number: 14 },
    // `SCHED_FIFO`.
    Capability { name: "cap_sys_nice", number: 23 },
];

/// No program was named.
pub const EXIT_USAGE: u8 = 2;
/// The launcher could not pass the capabilities on; the program was not started.
pub const EXIT_NO_CAPABILITIES: u8 = 125;
/// The program exists but could not be executed.
pub const EXIT_NOT_EXECUTABLE: u8 = 126;
/// The program was not found.
pub const EXIT_NOT_FOUND: u8 = 127;

/// `_LINUX_CAPABILITY_VERSION_3`: the 64 capability bits as two 32-bit words.
const VERSION_3: u32 = 0x2008_0522;

/// `struct __user_cap_header_struct`.
#[repr(C)]
struct Header {
    version: u32,
    pid: libc::c_int,
}

/// `struct __user_cap_data_struct`: one 32-bit word of each set.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Word {
    effective: u32,
    permitted: u32,
    inheritable: u32,
}

/// Bits 0 to 31, then bits 32 to 63.
type Sets = [Word; 2];

impl Capability {
    fn word(&self) -> usize {
        (self.number / 32) as usize
    }

    fn mask(&self) -> u32 {
        1 << (self.number % 32)
    }
}

/// Makes every one of [`CAPABILITIES`] ambient in this process.
///
/// The error names what is missing and the command that installs it.
pub fn raise() -> Result<(), String> {
    let mut header = Header { version: VERSION_3, pid: 0 };
    let mut sets = Sets::default();
    // SAFETY: `header` and `sets` have the layout version 3 of the call reads and writes.
    if unsafe { libc::syscall(libc::SYS_capget, &mut header, sets.as_mut_ptr()) } != 0 {
        return Err(format!("capget: {}", io::Error::last_os_error()));
    }

    let missing: Vec<&str> = CAPABILITIES
        .iter()
        .filter(|capability| sets[capability.word()].permitted & capability.mask() == 0)
        .map(|capability| capability.name)
        .collect();
    if !missing.is_empty() {
        return Err(format!("this file lacks {}. As root: {}", missing.join(", "), install()));
    }

    // Only a capability that is both permitted and inheritable can be made ambient.
    for capability in &CAPABILITIES {
        sets[capability.word()].inheritable |= capability.mask();
    }
    // SAFETY: as for `capget`.
    if unsafe { libc::syscall(libc::SYS_capset, &mut header, sets.as_ptr()) } != 0 {
        return Err(format!("capset: {}", io::Error::last_os_error()));
    }
    for capability in &CAPABILITIES {
        // SAFETY: the call takes plain integers.
        let raised = unsafe {
            libc::prctl(
                libc::PR_CAP_AMBIENT,
                libc::PR_CAP_AMBIENT_RAISE as libc::c_ulong,
                capability.number as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
            )
        };
        if raised != 0 {
            return Err(format!("raising {}: {}", capability.name, io::Error::last_os_error()));
        }
    }
    Ok(())
}

/// The command that puts the capabilities on this executable's file.
fn install() -> String {
    let names: Vec<&str> = CAPABILITIES.iter().map(|capability| capability.name).collect();
    let file = std::env::current_exe()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| "<this file>".into());
    format!("setcap {}=p {file}", names.join(","))
}
