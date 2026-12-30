//! A configuration's drivers without a ring and without a cycle: for a program that gives them
//! calls it has from elsewhere, such as a recording.

use super::{Checked, StartError, checked};
use crate::cycle::io::Target;
use crate::device::{Device, DeviceIo, DeviceSlot, Local, Moment, MoveRates, SdoAccess, Startup};
use crate::runtime::device_mail::{DeviceMail, DeviceMailEnd, SdoError, device_mail};
use crate::start::config::Config;
use ethercat_port::{MailboxWake, Reason, Value};

/// The drivers of a configuration, each called by its device's ring position. Panics at a
/// position without a device.
pub struct DriversAlone {
    drivers: Vec<DriverAlone>,
    targets: Vec<Target>,
    mail: DeviceMail,
    /// Takes the transfers the drivers ask for. Nothing answers them.
    asked: DeviceMailEnd,
}

struct DriverAlone {
    /// The driver with nothing but its configuration.
    configured: Box<dyn Device>,
    slot: DeviceSlot,
}

/// The drivers of `config` as every set-up of the ring gets them.
pub fn drivers_alone(config: Config) -> Result<DriversAlone, StartError> {
    let Checked { declared, kept, .. } = checked(config)?;
    let (mail, asked) = device_mail(declared.devices.len(), MailboxWake::default());
    let alone = |slot: DeviceSlot| DriverAlone { configured: slot.device.clone(), slot };
    Ok(DriversAlone {
        drivers: declared.devices.into_iter().map(alone).collect(),
        targets: kept,
        mail,
        asked,
    })
}

impl DriversAlone {
    fn driver(&mut self, position: u16) -> &mut DriverAlone {
        let mut drivers = self.drivers.iter_mut();
        drivers.find(|driver| driver.slot.position == position).expect("a declared device")
    }

    /// As at every set-up of the ring: from here on the driver is a new copy.
    pub fn set_up_anew(&mut self, position: u16) {
        let driver = self.driver(position);
        driver.slot.device = driver.configured.clone();
        driver.slot.sdo_pending = false;
    }

    pub fn startup(
        &mut self,
        position: u16,
        moment: Moment,
        bus: &mut dyn Startup,
    ) -> Result<(), String> {
        self.driver(position).slot.device.startup(moment, bus)
    }

    /// Calls the driver as the cycle does in this period.
    fn call<T>(
        &mut self,
        position: u16,
        (period, decoding, move_rates): (u64, bool, Option<MoveRates>),
        call: impl FnOnce(&mut dyn Device, &mut DeviceIo) -> T,
    ) -> T {
        let at = self.drivers.iter().position(|driver| driver.slot.position == position);
        let at = at.expect("a declared device");
        let slot = &mut self.drivers[at].slot;
        let mut io = DeviceIo {
            period,
            decoding,
            own: &slot.targets,
            targets: &mut self.targets,
            sdo: SdoAccess {
                mail: &mut self.mail,
                pending: &mut slot.sdo_pending,
                slot: at as u16,
                position,
            },
            move_rates,
        };
        let answer = call(&mut *slot.device, &mut io);
        while self.asked.transfer().is_some() {}
        answer
    }

    pub fn decode(&mut self, position: u16, period: u64, inputs: &[u8]) {
        self.call(position, (period, true, None), |driver, io| driver.decode(inputs, io));
    }

    pub fn sdo_done(
        &mut self,
        position: u16,
        period: u64,
        index: u16,
        sub: u8,
        answer: Result<&[u8], SdoError>,
    ) {
        self.driver(position).slot.sdo_pending = false;
        self.call(position, (period, true, None), |driver, io| {
            driver.sdo_done(index, sub, answer, io);
        });
    }

    /// `rates` is what a move is made with, as the cycle gives it with a move.
    pub fn apply(
        &mut self,
        position: u16,
        period: u64,
        target: Local,
        value: Value,
        rates: Option<MoveRates>,
    ) -> Result<(), Reason> {
        self.call(position, (period, false, rates), |driver, io| driver.apply(target, value, io))
    }

    pub fn encode(&mut self, position: u16, outputs: &mut [u8]) {
        self.driver(position).slot.device.encode(outputs);
    }
}
