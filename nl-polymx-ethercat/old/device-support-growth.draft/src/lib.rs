//! Throwaway draft for the design research in `device-support-growth.md`. Not project code.
//! `core_seam` stands for the shared part; each file in `devices` stands for one device crate.
pub mod blind_core;
pub mod core_seam;
pub mod devices {
    pub mod dual_axis;
    pub mod io_link;
    pub mod safety_plc;
    pub mod single_axis;
    pub mod terminal;
}
pub mod parts;
