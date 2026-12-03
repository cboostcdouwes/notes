# Round 1, generator A: industrial automation and fieldbus state of the art

## Reformulations
- Same purpose elsewhere: process/power-plant "first-out" annunciation (kept separate from SOE recording); protection-relay disturbance/fault recording (COMTRADE); PackML/ISA-TR88 Admin.StopReason / first-out fault; OPC UA Alarms & Conditions with event-time snapshot fields; IEC 61850 buffered reporting of a data set; device diagnosis (NAMUR NE 107, EtherCAT Diagnosis History 0x10F3, PLCopen Safety DiagCode).
- Wider: a machine-wide diagnosis model where every device publishes self-describing status found at runtime (OPC UA PLCopen OPC 30000, Sparkplug birth certificates, ETG diagnosis object).
- Narrower: "trip snapshot": freeze 7 x (State, Diag) plus the 29 status bits on the cycle where run-enabled falls, hand it out by sequence number.
- Inverted: the device keeps the record (EK1960 Diag History, latched FB state), so the server reads them after the stop; or the server works out the cause itself and publishes only the verdict.

## Worked-out options

A1. Server-side first-out / stop-reason record (PackML Admin.StopReason, first-out annunciator): in the edge cycle the cycle task copies all block State/Diag and the 29 status bits into a stop record with sequence number, timestamp and block names, latched until the next edge or reset; clients read or subscribe over gRPC; the live table is a separate call returning state 0 while absent. Source: https://reference.opcfoundation.org/specs/OPC-30050/6.3.4 ; https://mantis.opcfoundation.org/view.php?id=7533. Cost: low.
A2. Buffered, sequence-numbered change stream (IEC 61850 BRCB / OPC UA MonitoredItem queue): a data set of all blocks plus status bits; a report queued on every change with EntryID and cycle number, periodic integrity reports, resume from last EntryID, overflow flag; the edge is the report whose bits show the fall. Sources: https://www.beanit.com/iec-61850/tutorial/ ; https://reference.opcfoundation.org/specs/OPC-10000-4/5.13.1.5. Cost: medium (per-client ring, streaming, overflow/resync).
A3. Triggered disturbance recorder with pre/post-trigger ring (COMTRADE / TwinCAT Scope): ring of the last N cycles; the run-enabled edge or any block to SAFE/ERROR freezes N before and M after; retrievable fault record, optional COMTRADE export. Sources: https://infosys.beckhoff.com/content/1033/tcscope2/11171683723.html ; https://standards.ieee.org/standard/C37_111-2013.html. Cost: medium.
A4. Alarms & Conditions model (OPC UA Part 9, FactoryTalk tag-based alarms): each block a Condition (SourceName = block name), active in SAFE/ERROR, severity from Diag; each transition emits an event with snapshot fields; a "machine stopped" event carries the edge cycle's block table and status bits as associated values; ConditionRefresh for current state plus event subscription. Sources: https://reference.opcfoundation.org/specs/OPC-10000-9/4 ; https://www.rockwellautomation.com/en-fi/docs/factorytalk-services-platform/6-60/factorytalk-services-platform-help-ditamap/factorytalk-alarms-and-events-help/alarm-and-event-log-viewer/data-displayed-in-log-viewer.html. Cost: medium-high (retain/ack/refresh semantics).
A5. Self-describing "birth certificate" plus report-by-exception (MQTT Sparkplug B NBIRTH/DBIRTH): at start-up and on mapping change a birth message lists every block metric (name, type, alias, initial value 0); data messages carry alias and value on change; a new or removed block triggers a re-birth. Over gRPC as Describe + stream, or Sparkplug alongside. Source: https://www.eclipse.org/tahu/spec/sparkplug_spec.pdf. Cost: low-medium over gRPC.
A6. Block names from engineering export files (EtherCAT ENI, TwinCAT Safety Editor XML export, TwinSAFE Loader project): the server loads one at start-up and joins names to the read PDO mapping by index, subindex and bit offset; refuses or falls back on mismatch. Sources: https://public.acontis.com/manuals/EC-Monitor/3.3/html/ec-monitor/integration_processdata.html ; https://download.beckhoff.com/download/Document/automation/twinsafe/twincat3-safety-editor_xml-import_export_en.pdf. Cost: low-medium; which file the project team ships is open.
A7. Block names read from the device (CoE SDO Information service: Get Object/Entry Description) for each mapped info-data entry, if the TwinSAFE logic writes FB names there; unverified for the EK1960. Sources: https://content.helpme-codesys.com/en/libs/EtherCATStack/Current/CANopen_over_Ethercat/SdoInfo/ETC_CO_SdoInfoGetObjectDescription.html ; https://infosys.beckhoff.com/content/1033/tc3_io_intro/1446522251.html. Cost: low if supported; zero value if names are generic.
A8. Device-side record: EtherCAT Diagnosis History 0x10F3 / EK1960 Diag History (inverted): the server reads the device's timestamped diagnosis ring by SDO on the edge or when "new messages" is set, decodes it and passes it on beside the cyclic FB info. Sources: https://infosys.beckhoff.com/content/1033/ax86x0_objects/18347038475.html ; https://download.beckhoff.com/download/document/automation/twinsafe/ek1960_en.pdf. Cost: medium; unverified whether FB trips appear there.

## Other titles (not worked out)
- PackML StopReason as an array (TR88): the last N stop records.
- PLC-side first-out logic in the safety project: a latched "first tripped block" output mapped to the PDO.
- Server publishes only the verdict ("stopped by E-stop 3, channel discrepancy").
- PLCopen Safety DiagCode vocabulary as the common encoding.
- NAMUR NE 107 condensed status per block.
- OPC UA server inside the machine server (OPC 30000 CtrlFunctionBlock nodes).
- TwinCAT ADS-style symbol table: symbol upload plus sum-read by handle.
- TwinCAT EventLogger-style events with JSON attributes.
- Pilz PNOZmulti-style element ID to name table.
- Global cycle counter on every gRPC value.
- Server-side time-series history with "read at cycle N".
- Two-phase read: client sees the edge, then asks for the block table at cycle N from a short ring.
- Integrity-period full snapshots only, edge snapshot pinned.
- External data logger (iba PDA) tapping the process image.
- Flight-recorder file per stop written by the server.
- SOE recorder with per-block change timestamps.

## Search caveats
- EK1960/EL6910 FB info-data and Diag-History sections and OPC UA Part 9 snapshot fields seen only in tables of contents.
- Unconfirmed whether FB names appear in CoE entry names (A7) or in 0x10F3 (A8).
- First-out PLC implementation sources are vendor blogs.
