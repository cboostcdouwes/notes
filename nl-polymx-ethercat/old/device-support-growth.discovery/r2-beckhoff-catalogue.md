# R2: Beckhoff EtherCAT catalogue vs. a small custom master (fact-finding)

Retrieved 2026-12-14. Pages were read through a summarising fetch tool: counts are its tallies of the vendor tables (approximate), quotes are as it returned them. "unverified" = no source confirmed it in this run. No recommendations.

## 1. Catalogue size and families

- Beckhoff publishes no total count on the pages read. Source: https://www.beckhoff.com/en-en/products/i-o/ethercat-terminals/ (no counts shown).
- Terminal families by first digit: EK/EC1xxx + BK1xx0 couplers, EKxxxx bus couplers, EL/ED1xxx digital in, 2xxx digital out, 3xxx analog in, 4xxx analog out, 5xxx position measurement, 6xxx communication, EL/ED/ELM7xxx compact drive technology, EL/EDxxxx multi-functional, 9xxx system, ELMxxxx measurement, ELXxxxx Ex i, ELxxxx-0090 TwinSAFE SC, ELx9xx TwinSAFE. https://www.beckhoff.com/en-en/products/i-o/ethercat-terminals/
- Order-number counts from the tabular overviews (tables overlap: TwinSAFE, ELX, ELM and some EL2521/EL1xxx rows appear in more than one table):

| Table | Order numbers | Special-function rows named | Source |
|---|---|---|---|
| EL/ED1xxx digital in | 77 | timestamp EL1252/EL1254/EL1202, multi-timestamp EL1258/EL1259, oversampling EL1262/EL1264, counter EL1502/EL1512, safe input 3 | https://www.beckhoff.com/en-en/products/i-o/ethercat-terminals/el-ed1xxx-digital-input/tabular-product-overview/ |
| EL/ED2xxx digital out | 96 | timestamp EL2252/EL2212/EL2258, oversampling EL2262, PWM 9, frequency output EL2521/EL2522, relay 8, safe output 3 | https://www.beckhoff.com/en-en/products/i-o/ethercat-terminals/el-ed2xxx-digital-output/tabular-product-overview/ |
| EL/ED3xxx analog in (incl. 33 ELM, 17 ELX) | 180 | oversampling EL3702/EL3742, power measurement ~20, RTD 14, thermocouple 13, strain gauge 8+4, IEPE 5 | https://www.beckhoff.com/en-en/products/i-o/ethercat-terminals/el-ed3xxx-analog-input/tabular-product-overview/ |
| EL/ED4xxx analog out | 40 | oversampling EL4712/EL4732 | https://www.beckhoff.com/en-en/products/i-o/ethercat-terminals/el-ed4xxx-analog-output/tabular-product-overview/ |
| EL/ED5xxx position | 33 (5 are EL252x rows) | SSI 5, EnDat 3, BiSS 1, LVDT 1, SinCos 2, incremental 13, encoder simulation 6 | https://www.beckhoff.com/en-en/products/i-o/ethercat-terminals/el-ed5xxx-position-measurement/tabular-product-overview/ |
| EL/ED6xxx communication | 68 | serial 11, IO-Link master 3, PROFINET 6, PROFIBUS 4, CANopen 4, DeviceNet 4, EtherNet/IP 4, Ethernet switch port 2 (EL6601/EL6614), EtherCAT bridge 2 (EL6692/EL6695), external clock/PTP/GNSS 4, Modbus TCP 2, AS-i, HART, CC-Link, DALI, DMX, BACnet, M-Bus, TwinSAFE Logic 3 (EL6900/EL6910/EL6930) | https://www.beckhoff.com/en-en/products/i-o/ethercat-terminals/el-ed6xxx-communication/tabular-product-overview/ |
| EL/ED/ELM7xxx drive | 35 | servo 23 (10 TwinSAFE, 3 STO), stepper 8, DC motor 2, BLDC 1, EM7004 | https://www.beckhoff.com/en-en/products/i-o/ethercat-terminals/el-ed-elm7xxx-compact-drive-technology/tabular-product-overview/ |
| EL/ED9xxx system | 76 | potential distribution/supply, overcurrent protection 20, power supply 15, filter, EL9570 buffer, EL9576 brake chopper | https://www.beckhoff.com/en-en/products/i-o/ethercat-terminals/el-ed9xxx-system/tabular-product-overview/ |
| EK/EC1xxx, BK1xx0 couplers | 39 | coupler 13, ID-switch coupler EK1101 family, junction 8, extension 6, media converter 4, EtherCAT P EK13xx, integrated I/O EK18xx 4, TwinSAFE EK1914/EK1960 | https://www.beckhoff.com/en-en/products/i-o/ethercat-terminals/ek-ec1xxx-bk1xx0-ethercat-coupler/tabular-product-overview/ |
| EtherCAT Box EP/EPP/EPX/EQ/ER/ERP | 332 (EP 163, EPP 99, ER 54, EQ 8, EPX 7, ERP 1) | same function split as terminals (1xxx..9xxx) | https://www.beckhoff.com/en-en/products/i-o/ethercat-box/tabular-product-overview/ |

- Sum of the tables above: 976 order numbers, before removing overlaps and without EJ modules, EKxxxx bus couplers and drives. Derived from the rows above.
- EJ plug-in modules: 11 families mirroring the terminal split (coupler, DI, DO, AI, AO, position, communication, drive, system, TwinSAFE SC, TwinSAFE); count unverified. https://www.beckhoff.com/en-en/products/i-o/ethercat-plug-in-modules/
- Servo/stepper drive families: AX1000, AX5000, AX8000, AMP8000, AMP8500, AMI8100, ASI8100, plus the I/O drive terminals. Variant counts unverified. https://www.beckhoff.com/en-en/products/motion/servo-drives/
- Number of ESI device entries (each order number has several revisions; ES variants): unverified.
- Which EL9xxx/bus-end rows are passive (no ESC, invisible to the master): unverified; the table does not say. https://www.beckhoff.com/en-en/products/i-o/ethercat-terminals/el-ed9xxx-system/tabular-product-overview/

## 2. What the ESI holds

- ETG.2000 defines the ESI structure by XML schema, including EtherCAT P and SCI; ETG.2001 annotates the elements; current XSD 1.21 (2025-05-26). Specification and schema are ETG-member downloads; element-level content was not read. https://www.ethercat.org/ETG2000 , https://www.ethercat.org/en/downloads/downloads_981F0A9A81044A878CE329DC8818F495.htm
- "The input/output process data supported by the device are defined by the manufacturer in the ESI/XML description"; "The TwinCAT EtherCAT Master uses the ESI description to configure the slave correctly." https://infosys.beckhoff.com/content/1033/el6731/402899211.html
- PDOs flagged "F" (fixed) cannot be changed; where supported, input and output PDOs are switched together via a "PDO record (predefined PDO settings)"; a wrong assignment stops the slave before OP with "invalid SM cfg". https://infosys.beckhoff.com/content/1033/el6731/402899211.html
- PDO configuration is fixed, selectable or configurable; assignment objects 0x1C12/0x1C13, mapping objects 0x1600../0x1A00..; profile number in bits 0-15 and module profile number in bits 16-31 (MDP). https://www.ethercat.org/download/documents/EtherCAT_Device_Protocol_Poster.pdf (via search summary; PDF not opened)
- ESI carries identity (name + revision); the configured revision must be equal to or lower than the device's; a copy lives in the device EEPROM; some DC settings are read only at power-on. https://infosys.beckhoff.com/content/1033/ek1000/4348710539.html
- Without an ESI file TwinCAT can use the EEPROM copy ("OnlineDescription"), but "in complex slaves the size of the EEPROM may not be sufficient for the complete ESI". https://infosys.beckhoff.com/content/1033/el1052_el1054/1036998411.html (via search summary)
- Startup list ("values written whenever the system starts") and the CoE object display come from the XML description. https://infosys.beckhoff.com/content/1033/el1052_el1054/1036998411.html (via search summary)
- Public parser shows the schema's top-level shape: Vendor, Description, Group, Device, Profile, Sm, Pdo, PdoEntry, Mailbox, Module, Sdo. https://docs.rs/ethercat-esi/latest/ethercat_esi/
- Exact element names for mailbox protocol flags, CoE InitCmd, DC OpMode/AssignActivate, Slots/ModuleIdent, alternative SM mapping: unverified (schema not readable without membership). Indirect evidence that DC modes and module slots are descriptive data: `assign_activate` field in ROS 2 generic slave YAML (https://icube-robotics.github.io/ethercat_driver_ros2/user_guide/config_generic_slave.html); predefined PDO sets per operation mode on EL2596 (https://infosys.beckhoff.com/content/1033/el2596/8098080011.html, via search summary).
- What it does not hold (behaviour): no source read states this outright; unverified as a quote. Evidence: per-device read/write callbacks are C code in LinuxCNC-EtherCAT (https://github.com/linuxcnc-ethercat/linuxcnc-ethercat/blob/master/documentation/adding-drivers.md); an ethercrab example derives its PDI struct "based on looking at the ESI file and the Beckhoff InfoSys pages" (https://raw.githubusercontent.com/ethercrab-rs/ethercrab/main/examples/el3702-oversampling.rs).

## 3. How TwinCAT covers the catalogue

- ESI files in the TwinCAT config folder are the only input needed to generate a configuration online or offline; activated PDOs appear as variables in the tree for linking. https://infosys.beckhoff.com/content/1033/el1052_el1054/1036998411.html , https://infosys.beckhoff.com/content/1033/tc3_io_intro/1344982411.html (both via search summary)
- Motion: NC PTP (TC1250/TF5000) lists "EtherCAT CoE and SoE" drive interfaces; axis objects with "an identical configuration interface" are linked to a physical axis. https://www.beckhoff.com/en-en/products/automation/twincat/twincat-2/tx1250.html , https://beckhoff.com/tf5000 (via search summary)
- Separate PLC library sections exist for "AX5000 SoE" and "AX8000 CoE". https://download.beckhoff.com/download/document/automation/twincat3/TwinCAT_3_PLC_Lib_Tc2_MC2_Drive_EN.pdf (table of contents via search summary)
- AX8000 firmware handled through TC3 Drive Manager 2. https://infosys.beckhoff.com/content/1033/ax8000_fb/18381895307.html (via search summary)
- Safety: EL6910 "is programmed using the TwinCAT 3 Safety Editor"; "link unit between safe input and output signals"; up to 212 safe connections (FSoE, PROFIsafe). https://www.beckhoff.com/en-en/products/automation/twinsafe/twinsafe-hardware/el6910.html
- Safety project = logic, parameters, mapping, info data, each with its own checksum. https://download.beckhoff.com/download/Document/automation/twinsafe/ej6910en.pdf (via search summary)
- IO-Link: parameterisation "via ADS or ... the integrated IO-Link configuration tool"; the tool searches IODD files online. https://www.beckhoff.com/en-en/products/i-o/ethercat-terminals/el6xxx-communication/el6224.html , https://www.beckhoff.com/ej6224 (via search summary)
- Gateways: EL6751 CAN configuration = startup SDOs 0xF800, 0x8000 (optional 0x8001) "calculated in the EtherCAT configurator"; the terminal computes its own PDO mapping after 0x8000 is downloaded. https://infosys.beckhoff.com/content/1033/el6751/2519220363.html (via search summary)
- Oversampling data types in TwinCAT (arrays per cycle): unverified in TwinCAT docs; product page states sampling at "integer multiple (oversampling factor: n) of the bus cycle frequency". https://www.beckhoff.com/en-us/products/i-o/ethercat-terminals/el1xxx-digital-input/el1262.html (via search summary)
- Hot connect: TwinCAT recognises a group by ID, "includes the group in the process data traffic and changes the devices to OP state". https://infosys.beckhoff.com/content/1033/ethercatsystem/2469082763.html (via search summary)

## 4. Master features beyond cyclic exchange + CoE SDO

ETG.1500 master-class table as reproduced by a stack vendor (ETG PDF returned 403): https://www.acontis.com/de/features.html

- Distributed clocks: Class A required, Class B not mandatory; includes continuous propagation delay compensation and sync window monitoring. https://www.acontis.com/de/features.html
- DC master duties: measure propagation delay at startup by broadcast read, offset compensation, continuous drift compensation by a datagram at short intervals, compute SYNC shift times; reference clock = first DC-capable slave; examples of DC users are oversampling and timestamp terminals and drive control. https://infosys.beckhoff.com/content/1033/ethercatsystem/2469118347.html
- DC modes on a terminal (EL51xx): FreeRun/SM-synchronous (frame-triggered), DC-synchronous (SYNC0), "DC-Synchronous (input based)". https://infosys.beckhoff.com/content/1033/el5102/7882823435.html (via search summary)
- EL6601/EL6614: distributed clocks "no". https://infosys.beckhoff.com/content/1033/el6601_el6614/2349503115.html
- Which terminals refuse OP without DC: unverified.
- Oversampling/XFC: oversampling "requires a reliable time relationship between all system devices" via DC; rows: EL1262/EL1264, EL2262, EL3702/EL3742, EL4712/EL4732; timestamp rows: EL1252/EL1254/EL1258/EL1259, EL2252/EL2212/EL2258. https://download.beckhoff.com/download/Document/Application_Notes/DK9221-0809-0005.pdf (via search summary) and the section 1 tables
- EL3702 at factor 25: process image = cycle count + 25 samples per channel + next-latch start time (108 bytes), needs SYNC0 + SYNC1 and a DC-synchronised cycle. https://raw.githubusercontent.com/ethercrab-rs/ethercrab/main/examples/el3702-oversampling.rs
- SoE: AX5000 implements the SERCOS profile; parameters are IDNs (S-0-xxxx, P-0-xxxx) through the service channel "mapped to the EtherCAT mailbox"; process data as AT/MDT configured by S-0-0015/16/24; typical cycle 1-4 ms. https://infosys.beckhoff.com/content/1033/ax5000_usermanual/13129630859.html , https://infosys.beckhoff.com/content/1033/ax5000_idn_description/1039655307.html
- CoE drives: AX8000 documented with CoE objects incl. MDP 0xF030/0xF050 module lists; EP7211 has a DS402 object description; ASI8100 offers MDP and DS402 profiles with "the same parameters", different indices. Default profile per product: unverified. https://infosys.beckhoff.com/content/1033/ax8xxx_object/18797363083.html (via search summary), https://infosys.beckhoff.com/content/1033/ep7211/6885536139.html (title only), https://infosys.beckhoff.com/content/1033/asi8100_ba/17311528203.html
- FoE: ETG.1500 lists FoE protocol, firmware up/download and Boot state for both classes; Beckhoff terminal firmware (*.efw) is downloaded with the slave in BOOTSTRAP; some *.efw bundles include the ESI. https://www.acontis.com/de/features.html , https://infosys.beckhoff.com/content/1033/el27xx/4348714379.html (via search summary)
- EoE: ETG.1500 lists EoE protocol + virtual switch for both classes. https://www.acontis.com/de/features.html . That EL6601/EL6614 transport frames by EoE mailbox, and which other Beckhoff devices need EoE: unverified (technical-data page only says "all Ethernet (IEEE 802.3) based protocols"). https://infosys.beckhoff.com/content/1033/el6601_el6614/2349503115.html
- AoE: IO-Link device parameters on EL/EJ/ED6224 are reached by ADS forwarded "via AoE"; the terminal gets its own AoE NetID; port n = ADS port 0x1000+n-1; index group 0xF302; index offset = IO-Link index/subindex. Same page family for EP6224/EPP622x and EPI/ERI boxes. A CoE alternative is not described there. https://infosys.beckhoff.com/content/1033/el6224/6418828811.html , https://infosys.beckhoff.com/content/1033/ep6224_ep6228/10825982731.html
- AoE need for fieldbus gateways (EL67xx) and bridge (EL669x): unverified.
- VoE: listed for both classes in ETG.1500. https://www.acontis.com/de/features.html . Beckhoff devices that need VoE: unverified.
- FSoE: frames are "transmitted within the normal EtherCAT process data (inputs and outputs)"; "the EtherCAT MainDevice must support direct SubDevice to SubDevice communication" (ETG.1500); "The MainDevice software is part of the 'black channel'"; the safety logic (FSoE MainInstance) sits in a SubDevice or in a certified controller. https://www.acontis.com/de/safety-mit-fsoe-failsafe-over-ethercat.html
- FSoE safety content (CRC, sequence, watchdog) is produced and checked by the safety layer in the safety devices, not by the transport; SIL 3 per IEC 61508. https://www.acontis.com/en/safety-with-fsoe-failsafe-over-ethercat-2.html , https://en.wikipedia.org/wiki/EtherCAT
- FSoE frame layout as seen by an open master: per connection, command + connection ID + CRC words at 0x6000+(n<<4) / 0x7000+(n<<4) on the EL6900; the driver computes no CRC. https://raw.githubusercontent.com/linuxcnc-ethercat/linuxcnc-ethercat/master/src/devices/lcec_el6900.c
- Slave-to-slave copy: "via MainDevice (required for FSoE safety instances)", both classes. https://www.acontis.com/de/features.html
- Hot connect: three identification methods (SecondSlaveAddress, InputWord, Explicit Device Identification); EK1101/EK1501 use SSA + input word. Hot connect and cable redundancy are Feature Packs, outside Class A/B. https://infosys.beckhoff.com/content/1033/ethercatsystem/2469080715.html (via search summary), https://www.acontis.com/de/features.html
- Multiple cycle times: "Multiple tasks (multiple PDO update rates)" in both classes; sync units group process data per task with their own state. https://www.acontis.com/de/features.html , https://ethercat.org/download/documents/pcc0205_ethercat_twincat_e.pdf (via search summary)
- MDP: ETG.5001.1 general model, .3 fieldbus gateway profile (draft 0.1.2), .4 safety modules, .6220 IO-Link master; module lists 0xF030 (configured) / 0xF050 (detected). Whether the master must write 0xF030: unverified. https://ethercat.org/en/downloads/downloads_715D4CF690F241FDAD437BD1C3E0E5E4.htm , https://infosys.beckhoff.com/content/1033/ax8xxx_object/18797363083.html (via search summary)
- EtherCAT P: "100% EtherCAT-compatible"; difference is power on the signal wires; no master requirement stated. https://www.beckhoff.com/en-en/products/i-o/ethercat-p/
- CoE completeness expected of a master (both classes): segmented transfer, complete access, SDO info, emergency. https://www.acontis.com/de/features.html

## 5. ethercrab today

Version read: 0.7.1 on docs.rs (released 2026-03-23), plus `main` (Unreleased section, 876 commits).

- README checked items: async API, no_std, "Autoconfigure SubDevices from their EEPROM (SII) data during startup" incl. "configuration using CoE data", SDO read/write, distributed clocks (topology delays, static drift compensation, cyclic sync in OP), basic CiA402. Unchecked: higher-level DS402 API, LinuxCNC HAL, "Load SubDevice configurations from ESI XML files". https://raw.githubusercontent.com/ethercrab-rs/ethercrab/main/README.md
- CoE API: `sdo_read`, `sdo_write`, `sdo_read_array`, `sdo_write_array`, SDO info (`sdo_info_object_description_list`, `sdo_info_object_quantities`); `sdo_write` doc: "currently only supports expedited SDO downloads (4 bytes maximum)"; complete access and segmented download not mentioned. https://docs.rs/ethercrab/latest/ethercrab/struct.SubDeviceRef.html
- CoE emergency surfaced as a mailbox error (0.6.0 #239); real abort codes (0.7.0 #313). https://raw.githubusercontent.com/ethercrab-rs/ethercrab/main/CHANGELOG.md
- PDO configuration: automatic from EEPROM; EEPROM is the source of truth for SyncManager types (0.7.0 #330); manual assignment by application SDO writes in PRE-OP; "escape hatch for manual PDI configuration" is an open WIP PR (#243, 2024). https://raw.githubusercontent.com/ethercrab-rs/ethercrab/main/CHANGELOG.md , https://github.com/ethercrab-rs/ethercrab/issues?q=FoE+OR+EoE+OR+SoE+OR+hotplug+OR+%22slave+to+slave%22+OR+FSoE
- DC: `set_dc_sync` (`DcSync::Sync01 { sync1_period }` exists), `configure_dc_sync` (start_delay, sync0_period, sync0_shift), `tx_rx_dc`, `tx_rx_sync_system_time`. https://docs.rs/ethercrab/latest/ethercrab/subdevice_group/struct.SubDeviceGroup.html
- Oversampling: `SubDevice::set_oversampling` (PDO index, multiplier) since 0.7.0 (#351); EL3702 example. https://raw.githubusercontent.com/ethercrab-rs/ethercrab/main/CHANGELOG.md , https://raw.githubusercontent.com/ethercrab-rs/ethercrab/main/examples/el3702-oversampling.rs
- Groups: every detected SubDevice must be assigned to a group in `init`; each group has its own PDI and is driven by its own `tx_rx*` calls; example runs two groups at 3 ms and 5 ms in separate tasks. https://docs.rs/ethercrab/latest/ethercrab/struct.MainDevice.html , https://raw.githubusercontent.com/ethercrab-rs/ethercrab/main/examples/multiple-groups.rs
- FoE: not in 0.7.1 docs or changelog. `main` has `subdevice_in_boot` (BOOT-state closure, #413 merged 2026-12-13) and `examples/foe.rs`, which performs no file transfer; PR #389 "Add FoE VoE support" is closed. https://raw.githubusercontent.com/ethercrab-rs/ethercrab/main/examples/foe.rs , https://github.com/ethercrab-rs/ethercrab/issues?q=FoE+OR+EoE+OR+SoE+OR+hotplug+OR+%22slave+to+slave%22+OR+FSoE
- SoE: not in 0.7.1; PR #396 "SoE implementation" open (2026-11-23), #379 closed. Same issue-search URL.
- EoE, AoE: no API, changelog entry or issue title found; `MailboxType` enum names EoE/FoE/SoE. https://docs.rs/crate/ethercrab/latest/source/src/mailbox.rs (via search summary)
- FSoE: open issue #378 (2026-09-10). Slave-to-slave copy: no API found; PDI bytes are exposed to the application (`inputs_raw`, `outputs_raw_mut`). https://docs.rs/ethercrab/latest/ethercrab/struct.SubDeviceRef.html
- Hot connect, cable redundancy, ENI: not mentioned in docs, README or changelog. https://raw.githubusercontent.com/ethercrab-rs/ethercrab/main/CHANGELOG.md
- ESI: the org hosts a fork `ethercat-esi`; not integrated per README. https://github.com/ethercrab-rs

## 6. Other open masters

- LinuxCNC-EtherCAT device list: 275 rows, 212 Beckhoff; "partial list", "Not all devices are equally supported". https://raw.githubusercontent.com/linuxcnc-ethercat/linuxcnc-ethercat/master/documentation/DEVICES.md , https://github.com/linuxcnc-ethercat/linuxcnc-ethercat
- Rows per driver: el3xxx 50, el4xxx 27, el1xxx 25, el2xxx 23, digitalcombo 23 (148 rows in five family drivers); omrg5 23, leadshine_stepper 13, el31x2 7, el95xx 6, rtec 6, ax5100 5, el41x2 5, passive 5; 29 drivers with one device each (el5002..el7411, el6900, el1904, el2904, el1918_logic, ax5805 ...). Same DEVICES.md URL.
- Source layout: about 65 `lcec_*.c` files in `src/devices`, of which 7 shared class files (`class_ain`, `class_aout`, `class_din`, `class_dout`, `class_enc`, `class_cia402`, `class_ax5`), plus `lcec_generic.c`, `lcec_mdp_coupler.c`, `lcec_passive.c`. https://github.com/linuxcnc-ethercat/linuxcnc-ethercat/tree/master/src/devices
- A driver = C file with a `types[]` table (name, VID, PID, flags, init) + `proc_read`/`proc_write`; a similar device is one more row ("You shouldn't have to edit any other files"). https://github.com/linuxcnc-ethercat/linuxcnc-ethercat/blob/master/documentation/adding-drivers.md
- Generic driver: XML only (`<syncManager>`, `<pdo>`, `<pdoEntry>`, `<complexEntry>`, `<sdoConfig>`, `<idnConfig>`, `<dcConf>`, `<initCmds>`), "maps specific LinuxCNC pins directly to EtherCAT PDOs, without needing any code"; sync units with cycle = integer multiple of the master period. https://github.com/linuxcnc-ethercat/linuxcnc-ethercat/blob/master/documentation/configuration-reference.md
- Beckhoff coverage against section 1: 212 of roughly 1000 order numbers; code exists for AX5100/AX5200 (SoE), EL6900/EL1918 logic + EL1904/EL2904 (FSoE), EL6021 serial, EL70x1/EL7041/EL7211/EL7342/EL7411 drives; none for IO-Link, fieldbus gateways, EoE terminals in the file list. https://github.com/linuxcnc-ethercat/linuxcnc-ethercat/tree/master/src/devices
- It runs on the IgH master (own rebuilt package). https://github.com/linuxcnc-ethercat/linuxcnc-ethercat
- IgH EtherLab: features list CoE, EoE, FoE, VoE, domains, bus scan after topology change, "Detailed configuration of the slaves' PDOs and SDOs"; API also has SoE IDN (`ecrt_slave_config_idn`), DC (`ecrt_slave_config_dc`, reference-clock sync), redundancy state. https://gitlab.com/etherlab.org/ethercat/-/raw/stable-1.6/FEATURES.md , https://docs.etherlab.org/ethercat/1.6/doxygen/group__ApplicationInterface.html
- IgH has no per-device drivers in the part read: the application creates a slave config by alias, position, vendor ID, product code, then supplies PDO assignment/mapping, SDOs, IDNs, DC itself. https://docs.etherlab.org/ethercat/1.6/doxygen/group__ApplicationInterface.html
- SOEM: library with `ec_coe.c`, `ec_foe.c`, `ec_soe.c`, `ec_eoe.c`, `ec_dc.c`, `ec_config.c`; samples `slaveinfo`, `firm_update`, `eoe_test`, `eni_test`, `eepromtool`. Its configuration approach (auto-mapping from SII/CoE, per-slave hooks) and any ESI use: unverified (docs site requires login). https://github.com/OpenEtherCATsociety/SOEM/tree/master/src , https://github.com/OpenEtherCATsociety/SOEM/tree/master/samples
- ROS 2 `ethercat_driver_ros2` (on IgH): `GenericEcSlave` plugin driven by YAML (vendor_id, product_id, assign_activate, sdo, rpdo/tpdo channels with type/mask/factor/offset, sm); examples EL3104 and EL2008; a C++ `EcSlave` plugin is written "for a specific device or a specific device profile" (CiA402 plugin provided). Plugin list and counts: unverified. https://icube-robotics.github.io/ethercat_driver_ros2/user_guide/config_generic_slave.html , https://icube-robotics.github.io/ethercat_driver_ros2/developer_guide/new_plugin.html
- Data vs code share: LinuxCNC-EtherCAT 148/275 rows in five family tables, about 60 device files for 275 rows; IgH and SOEM ship no device rows; ROS 2 driver ships one generic and one CiA402 plugin. Derived from the bullets above.

## Closing table

| Device class | Data only? | Needs device or class code | Needs a master/core feature (which) |
|---|---|---|---|
| Couplers, junctions, extensions, media converters (EK1xxx, EP/EPP junctions) | Yes | No | Only with ID-switch groups: hot connect |
| System/supply terminals (EL9xxx) | Yes where they have process data; passive ones unverified | No | None |
| Plain digital in/out (EL1xxx, EL2xxx, EP1/2xxx) | Yes | No | None |
| Standard analog in/out, RTD/TC, power measurement (EL3xxx, EL4xxx) | Yes: PDO set + CoE startup values | Optional per-class scaling (family drivers in LinuxCNC) | CoE SDO; large objects need segmented transfer |
| Timestamp and oversampling XFC (EL12x2/EL125x, EL22x2/EL225x, EL37x2, EL47x2) | PDO layout + oversampling factor are data | Class code for time/sample handling | DC (SYNC0/SYNC1), DC-synchronised cycle, PDI sized by factor, DC time visible to the application |
| ELM measurement terminals | PDO layout + CoE settings (unverified detail) | Unverified | DC/oversampling (unverified per model) |
| Position/encoder (EL5xxx) | Mostly: PDO set + CoE settings | Class code (latch, overflow; `class_enc` in LinuxCNC) | DC for DC-synchronous modes |
| Serial terminals (EL60xx) | No | Device code (LinuxCNC has a hand-written EL6021 driver; handshake detail unverified) | None beyond cyclic + CoE |
| IO-Link masters (EL/EJ/ED6224, EP622x) | Port set-up as CoE data (unverified detail) | Code for per-port device data and parameter access | AoE mailbox (ADS, index group 0xF302); MDP slots |
| Fieldbus gateways (CANopen, PROFIBUS, PROFINET, EtherNet/IP, DeviceNet...) | No: process image depends on the downstream network | Configuration generator (startup SDOs 0xF800/0x8000); terminal computes its PDO mapping | CoE with large objects; AoE need unverified |
| Ethernet switch-port terminals (EL6601/EL6614) | Unverified | Unverified | EoE + virtual switch (per ETG.1500; device use unverified) |
| EtherCAT bridge, external clock (EL669x, EL668x) | Unverified | Unverified | Unverified (DC external sync likely concerned; not confirmed) |
| Stepper/DC/servo terminals (EL70xx, EL73xx, EL72xx, ELM72xx, EP7xxx) | PDO set + startup list are data | Class code: drive state machine (MDP 742 or DS402) | CoE; DC for synchronous servo modes (per-model requirement unverified) |
| AX5000 servo drives | No | Class code (SERCOS profile, IDN parameters) | SoE mailbox; DC |
| AX8000, AMP8000, AMI/ASI8100 | PDO set per module/slot | Class code (CoE drive profile) | CoE incl. MDP modules; DC; FoE/BOOT for firmware; FSoE copy if safety is used |
| TwinSAFE logic + safe I/O + safe drives (EL69xx, EK1960, ELx9xx, -9016/-9018) | FSoE PDO layout and connection table are data | None for safety content (computed in the safety devices); safety project comes from the vendor editor | Slave-to-slave copy of FSoE frames every cycle |
| TwinSAFE SC (-0090) | Unverified | Unverified | Unverified |
| Firmware update of any device | n/a | n/a | BOOT state + FoE |
| EtherCAT P devices (EPP, EK13xx) | Same as their EP/EK equivalents | Same | None stated |
| Optional/removable stations | n/a | n/a | Hot connect (ID by second address, input word or explicit ID) |
| Stations on different cycle times | n/a | n/a | Multiple tasks/sync units (groups) |

## Searches run (29)

1. Beckhoff EtherCAT Terminals product overview number of terminals EL ES ELM EK categories digital analog position communication motion
2. ethercrab Rust crate README features distributed clocks SDO EoE FoE SoE support
3. linuxcnc-ethercat supported devices list generic driver lcec devices.md Beckhoff
4. EtherCAT Slave Information ESI specification ETG.2000 contents PDO mailbox InitCmd DC OpMode modules slots
5. ethercrab github issue FoE EoE "SoE" support mailbox protocols not supported
6. ETG.2000 EtherCAT Slave Information specification ESI XML elements Vendor Device RxPdo TxPdo Mailbox CoE InitCmd Dc OpMode Slots Modules AlternativeSmMapping
7. Beckhoff AX5000 SoE Servo drive profile over EtherCAT IDN; AX8000 CoE CiA402 DS402 EoE FoE
8. Beckhoff EL6224 IO-Link master AoE ADS over EtherCAT parameter access IODD TwinCAT IO-Link configuration tool
9. FSoE Safety over EtherCAT black channel standard master copies safety frames FSoE master slave-to-slave communication EL6910 TwinSAFE connection
10. ETG.1500 EtherCAT Master Classes Class A Class B feature list slave-to-slave hot connect FoE EoE SoE AoE VoE distributed clocks
11. Beckhoff infosys EtherCAT oversampling terminals EL3702 EL1262 EL2262 distributed clocks required DC-synchronous oversampling factor timestamp EL1252 EL2252 XFC
12. Beckhoff EL6601 EL6614 Ethernet over EtherCAT EoE switch port terminal; EL6695 bridge AoE EoE FoE; EL6751 CANopen master ADS configuration
13. Beckhoff infosys EL6224 "AoE" IO-Link parameter access ADS port 0x1000 NetID "index group" 0xF302 ISDU
14. Beckhoff infosys TwinSAFE EL6910 EL1904 FSoE "process image" TwinCAT standard master copies safety telegrams between EL6910 and safe terminals "TwinSAFE connection"
15. Beckhoff infosys EtherCAT distributed clocks operation modes "SM-synchronous" "DC-synchronous" "FreeRun" terminals "DC-synchronous (input based)" which terminals require
16. IgH EtherLab EtherCAT master features documentation CoE SoE EoE FoE VoE distributed clocks application configures PDOs ecrt_slave_config_pdos no slave drivers ESI
17. Beckhoff I/O portfolio "more than" EtherCAT Terminals signal types number of different I/O products "EtherCAT Box" EP EPP EJ "over" 1000
18. Beckhoff AX8000 "CoE" "CiA 402" OR "DS402" OR "MDP 742" drive profile EtherCAT; AX5000 "SoE" default "CoE" switchable firmware
19. Beckhoff infosys EtherCAT ESI "device description" XML contents TwinCAT "online description" EEPROM "ESI" PDO "process data" "startup list" what TwinCAT uses ESI for
20. ETG.2001 ESI annotation elements "AlternativeSmMapping" "Exclude" "InitCmd" "AssignActivate" "OpMode" "Slots" "ModuleIdent" "Mailbox" "CompleteAccess" "PdoAssign" "PdoConfig" "Dictionary" "ESC" "VendorSpecific"
21. TwinCAT EtherCAT "Hot Connect" group "Sync Unit" different cycle times tasks "slave-to-slave" OR "copy" TwinSAFE EL6900 infosys "ID switch" EK1101
22. Beckhoff infosys TwinCAT EtherCAT slave "Process Data" tab "Predefined PDO Assignment" "PDO Assignment" "Startup" tab "Slots" tab "DC" tab "Operation Mode" device description ESI
23. ETG.5001 Modular Device Profile MDP slots modules 0xF030 "configured module ident list" 0xF050 master must download module configuration fieldbus gateway IO-Link master profile 6220
24. TwinSAFE "FSoE" telegrams "EtherCAT master" copies "from the" EL6900 "to the" EL2904 standard PLC not safety relevant "black channel" Beckhoff application guide communication cycle
25. Beckhoff infosys EtherCAT "Hot Connect" group EK1101 ID switch "second slave address" OR "Explicit Device Identification" TwinCAT topology optional slaves
26. Beckhoff firmware update EL terminals "FoE" BOOTSTRAP state infosys "Firmware Update EL/ES/EM/ELM/EPxxxx" controller firmware *.efw ESI EEPROM update
27. TwinCAT NC PTP axis drive interface supported EtherCAT drives "SoE" "CoE" DS402 "MDP 742" AX5000 AX8000 EL72xx EL70xx NC axis link process data automatically
28. SOEM Simple Open EtherCAT Master features CoE SoE FoE EoE AoE distributed clocks "slaveinfo" automatic configuration SII PDO mapping "ec_config_init" hot plug recover redundancy
29. Beckhoff EL6751 CANopen master EtherCAT configuration "CoE" objects 0x8000 node configuration "ADS" "AoE" third-party EtherCAT master without TwinCAT "MDP" fieldbus gateway

Pages that refused a fetch (403/404/login): ETG.1500 PDF and safety page on ethercat.org, SOEM docs (docs.rt-labs.com, docs.ros.org), Kollmorgen ESI/ENI page, Control Engineering and automation.com FSoE articles, EL6224 PDF, `ethercat-esi` struct sources.
