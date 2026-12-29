// rejoin <rounds> <seconds>: brings the ring to OP again and again on one MainDevice in one process. After the
// rounds it exchanges every ms with channel 1 on, and starts the ring over whenever exchanges fail for 20 in a row.
use ethercrab::{std::{ethercat_now, tx_rx_task}, subdevice_group::Op, DefaultLock, MainDevice, MainDeviceConfig, PduStorage, SubDeviceGroup, Timeouts};
use std::time::{Duration, Instant};
static PDU: PduStorage<16, { PduStorage::element_size(1100) }> = PduStorage::new();
type Group = SubDeviceGroup<32, 256, DefaultLock, Op>;
const WHOLE: u16 = 2;

/// The group in OP, and how long discovery, SAFE-OP and OP took, in ms.
async fn bring_up(m: &MainDevice<'_>) -> Result<(Group, Vec<String>, [f64; 3]), String> {
    let t0 = Instant::now();
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
    let g = m.init_single_group::<32, 256>(ethercat_now).await.map_err(|e| format!("init: {e:?}"))?;
    let names: Vec<String> = (0..g.len()).map(|i| g.subdevice(m, i).unwrap().name().to_string()).collect();
    if names != ["EK1100", "EL2008"] { return Err(format!("found {names:?}")); }
    let found = ms(t0);
    let g = g.into_safe_op(m).await.map_err(|e| format!("safe-op: {e:?}"))?;
    let safe = ms(t0) - found;
    g.tx_rx(m).await.map_err(|e| format!("exchange in safe-op: {e:?}"))?;
    let g = g.into_op(m).await.map_err(|e| format!("op: {e:?}"))?;
    let op = ms(t0) - found - safe;
    Ok((g, names, [found, safe, op]))
}

async fn exchange(g: &Group, m: &MainDevice<'_>, on: bool) -> Result<(), String> {
    g.subdevice(m, 1).unwrap().outputs_raw_mut()[0] = on as u8;
    match g.tx_rx(m).await {
        Ok(r) if r.working_counter == WHOLE && r.all_op() => Ok(()),
        Ok(r) => Err(format!("working counter {}, all_op {}", r.working_counter, r.all_op())),
        Err(e) => Err(format!("{e:?}")),
    }
}

#[tokio::main]
async fn main() {
    let arg = |i: usize, d: u64| std::env::args().nth(i).map_or(d, |s| s.parse().unwrap());
    let (rounds, seconds) = (arg(1, 50), arg(2, 0));
    let (tx, rx, pdu) = PDU.try_split().unwrap();
    // The draft's time limits, but for the EEPROM's.
    let t = Timeouts { eeprom: Duration::from_millis(200), wait_loop_delay: Duration::from_millis(2), mailbox_response: Duration::from_millis(1000), ..Timeouts::default() };
    let m = MainDevice::new(pdu, t, MainDeviceConfig::default());
    tokio::spawn(tx_rx_task("enp66s0", tx, rx).unwrap());
    let (mut took, mut gaps, mut errors) = (vec![], vec![], 0);
    let mut last: Option<Instant> = None;
    for r in 0..rounds {
        match bring_up(&m).await {
            Err(e) => { errors += 1; println!("round {r}: {e}"); }
            Ok((g, _, t)) => {
                took.push(t);
                for n in 0..200 {
                    if let Err(e) = exchange(&g, &m, true).await { errors += 1; println!("round {r} exchange {n}: {e}"); break; }
                    if n == 0 { if let Some(l) = last { gaps.push(l.elapsed().as_secs_f64() * 1e3) } }
                    last = Some(Instant::now());
                    tokio::time::sleep(Duration::from_micros(500)).await;
                }
            }
        }
    }
    let show = |what: &str, mut v: Vec<f64>| { v.sort_by(f64::total_cmp); if !v.is_empty() { println!("{what:<34} least {:.0}  median {:.0}  most {:.0} ms", v[0], v[v.len() / 2], v[v.len() - 1]) } };
    println!("{} of {rounds} rounds reached OP, {errors} errors", took.len());
    show("discovery", took.iter().map(|t| t[0]).collect());
    show("to SAFE-OP", took.iter().map(|t| t[1]).collect());
    show("to OP", took.iter().map(|t| t[2]).collect());
    show("last to first exchange, output on", gaps);
    if seconds == 0 { return }

    let end = Instant::now() + Duration::from_secs(seconds);
    let clock = Instant::now();
    let now = || clock.elapsed().as_secs_f64();
    let mut failed_since: Option<Instant> = None;
    let mut said = String::new();
    'over: while Instant::now() < end {
        let (g, _, t) = match bring_up(&m).await {
            Ok(up) => up,
            Err(e) => { if e != said { println!("{:8.2} s start over failed: {e}", now()); said = e } tokio::time::sleep(Duration::from_millis(200)).await; continue }
        };
        println!("{:8.2} s in OP, start took {:.0} ms{}", now(), t.iter().sum::<f64>(), failed_since.take().map_or(String::new(), |f| format!(", {:.2} s after the first failure", f.elapsed().as_secs_f64())));
        said.clear();
        let mut failed = 0;
        while Instant::now() < end {
            match exchange(&g, &m, true).await {
                Ok(()) => { if failed > 0 { println!("{:8.2} s exchanges again after {failed} failures, without a start", now()) } failed = 0; failed_since = None }
                Err(e) => {
                    if failed == 0 { println!("{:8.2} s exchange failed: {e}", now()) }
                    failed_since.get_or_insert_with(Instant::now);
                    failed += 1;
                    if failed == 20 { println!("{:8.2} s starting over: {e}", now()); continue 'over }
                }
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }
    println!("{:8.2} s end", now());
}
