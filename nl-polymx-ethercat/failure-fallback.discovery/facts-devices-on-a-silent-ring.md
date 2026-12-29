Fact-finding done. No code or repo files changed, and nothing was tested on hardware.

**Key points for a fallback design**
- Simple terminals drop outputs on their own but stay in OP. The next successful process data write restores the outputs with no new command, unless the server sends safe values first.
- EL2008 can only switch off (default) or, with the watchdog disabled, hold.
- Neither drive manual states what the motor does on SM watchdog expiry. This is the main unknown and needs a rig test.

**1. EL2008 and simple EL2xxx**
- Watchdog registers, set by the master (stated; ESC datasheet sec. II, 2.39-2.42, p. II-46/47):
  - 0x0400 is the divider, reset value 2498 (100 us).
  - 0x0410 is the PDI time, reset value 1000.
  - 0x0420 is the process-data (SM) time, reset value 1000, so 100 ms. 0 disables it.
  - 0x0440 bit 0 reads 0 when expired; the master can only read it. 0x0442 counts expiries.
  - One process-data watchdog covers all SyncManagers, so it is not per channel.
- On expiry, outputs go FALSE and the terminal stays in OP. The watchdog resets on the next successful process data (stated; EL20xx manual v5.2, sec. 3.3; EtherCAT System Manual 6.1.0, p. 299-300).
- Disabling: 0x0420 = 0, only from terminal revision -0016. Beckhoff warns outputs are then not made safe (stated; same pages). The installed revision was not checked.
- Holding last state: only by disabling the watchdog, which applies to the whole terminal (inferred). EL2008 has no per-channel safe-state objects or CoE list (inferred: its manual section describes none, and the manual says simple I/O usually has no CoE).
- A slave may refuse a changed watchdog setting with AL 0x001F (stated; System Manual p. 314).
- Variants with configurable fallback (all stated):
  - EL2014: per channel, 0x80n0:01 "Safe State Active" (default 1; 0 holds the state) and 0x80n1:01 value (default off). After the bus error, the output follows process data again (EL20xx manual v5.2, EL2014 chapter).
  - EL2262: ESC registers 0x0F00/0x0F01, per channel: 0, 1, hold, repeat, alternate or high-impedance; needs FW09+ (https://infosys.beckhoff.com/content/1033/el2262/1909469963.html).
  - EL2502 (PWM): 0x80n0:05 default value, ramp or last value, with 0x80n0:13 (https://infosys.beckhoff.com/content/1033/el2502-0005/13441053195.html, seen only as a search summary).
  - Not checked: EL2212, EL2521, EL2535, EL2574 and others.

**2. EL4002 / EL40xx** (stated; EL40xx manual v3.5, object description and "Watchdog, index 0x80x0:05"; https://infosys.beckhoff.com/content/1033/el40xx/1848117131.html)
- Per channel (0x8000, 0x8010; the channel numbering is inferred from the 0x80n0 notation):
  - :05 "Watchdog": 0 = default output value (factory setting), 1 = ramp to it, 2 = hold last value.
  - :13 "Default output": INT16, default 0.
  - :14 "Default output ramp": digits/ms, default 0xFFFF.
- So by factory setting the output goes to 0 on watchdog. There is no separate "user default output" sub-index; :13 is it.
- The trigger is the same SM watchdog, and output resumes when data returns (https://infosys.beckhoff.com/content/1033/el40xx/8999166987.html).
- CoE settings are stored in the terminal's EEPROM and are lost on replacement unless in the master's startup list (stated; EL40xx manual sec. 3.5).

**3. iX7NH** (local `docs/devices/ix7nh/ix7nhusermanual.pdf`)
- ERR LED double flash means "Sync Manager Watchdog error" (stated; p. 4-4).
- No object 0x6007 Abort Connection Option Code is listed (my search found "0x6007" only as a Modbus address, mapped to 0x605E).
- Option codes (stated; p. 10-99/100 and the object pages around them):
  - 0x605A quick stop: default 2, decelerates on 0x6085.
  - 0x605B shutdown: default 0.
  - 0x605C disable operation: default 1, decelerates.
  - 0x605D halt: default 0.
  - 0x605E fault reaction: only value 0, "motor will retain the free-run state".
- Dynamic brake 0x2012 governs stopping at servo off; default 0 stops with the dynamic brake, then releases it (stated; 0x2012 object and sec. 6.12, p. 6-40).
- **Not found:** whether watchdog expiry raises a servo alarm, runs a fault reaction, or servos off; so whether the motor brakes, runs free or holds. I saw no EtherCAT-loss alarm in the alarm list, and one web search found nothing.
- Inferred: the drive leaves OP to SAFE-OP with 0x001B. If it treats this as a fault, 0x605E = 0 means free run.
- Inferred: the watchdog time is set through 0x0400/0x0420, as usual for slaves with firmware (System Manual p. 299). Not confirmed for this drive.

**4. ECOMODUL**
- ERR LED (stated; Installation and Operating Instructions 16.1, Table 9):
  - Double flash: SM watchdog timeout.
  - On: PDI watchdog / application controller failure.
  - Single flash: autonomous state change (their example is OP to ERROR-SAFEOP).
- 0x6007, per axis with offset for the other axis (stated; object manual "Handbuch Objektverzeichnis_EN", sec. 5.24.6, p. 226):

  | Value | Reaction |
  |---|---|
  | -3 | No error display, acts per 0x605A |
  | 0 | No error display, emergency telegram only |
  | 1 | Communication error, acts per 0x605E |
  | 2 | Drive off at once, motor free |
  | 3 | Acts per 0x605A |
  | 4 or other | Function disabled |

- The manual says 0x6007 applies to "synchronous operation and nodeguarding". It does not say the EtherCAT SM watchdog triggers it, and gives no default for DS402.
- Project note `Notes/nl-polymx-ethercat/ecomodul/HANDOFF.md:50` records `0x6007 = 0` on the unit. Inferred from the table: a running move then continues.
- Defaults (stated; p. 228-230):
  - 0x605A = 0, axis coasts.
  - 0x605B = 0, coasts.
  - 0x605C = 0, coasts.
  - 0x605E = 0, coasts. Other values: 1-3 are ramps, -1 is short-circuit brake, -2 is positioning (ECOVARIO only).
- One digital output per axis drives the motor brake (stated; Instructions 16.1). Its behaviour on communication loss: **not found**.

**5. Watchdog expiry and the state machine**
- AL status 0x001B is "Sync manager watchdog", from O or S to S+E (stated; System Manual p. 313). Outputs are safe in SAFE-OP (p. 142).
- Terminals without a processor: the ESC watchdog removes the digital outputs (not driven, or driven low) and sets the status and counter registers (stated; ESC datasheet sec. I, ch. 13, p. I-89). The state stays OP (stated; EL20xx manual 3.3). So a state check alone does not show that outputs dropped.
- Devices with a processor: firmware runs the watchdog, timing may be less exact (stated; System Manual p. 299), and typically goes to SAFE-OP + error 0x001B (inferred from p. 313 and vendor summaries seen in search only). I did not obtain the ETG specification text.

**Source caveats**
- Beckhoff's terminal PDF links returned HTML, so the EL20xx v5.2 and EL40xx v3.5 manuals are older mirror copies: https://filfar.by/PDF/beckhoff/EL20xx_EL2124en.pdf and https://filfar.by/PDF/beckhoff/el40xxen.pdf.
- ESC datasheets: https://download.beckhoff.com/download/document/io/ethercat-development-products/ethercat_esc_datasheet_sec1_technology_2i3.pdf and `..._sec2_registers_3i0.pdf`.
- System Manual: local `docs/devices/ek1960/ethercatsystem_en.pdf`.
- ECOMODUL manuals: `/home/cboost/Cboost/ethercat_testing/`.
