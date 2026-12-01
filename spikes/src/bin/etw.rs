//! Spike (d): does ETW Microsoft-Windows-Kernel-Network give per-process byte counts? Needs admin.
//! Listens 20 s, sums the "size" field per (PID, event id).
use ferrisetw::parser::Parser;
use ferrisetw::provider::Provider;
use ferrisetw::schema_locator::SchemaLocator;
use ferrisetw::trace::UserTrace;
use ferrisetw::EventRecord;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn main() {
    let totals: Arc<Mutex<HashMap<(u32, u16), (u64, u64)>>> = Arc::default(); // (pid, event) -> (bytes, events)
    let errors = Arc::new(Mutex::new(0u64));
    let (t, e) = (totals.clone(), errors.clone());
    let cb = move |record: &EventRecord, locator: &SchemaLocator| {
        let Ok(schema) = locator.event_schema(record) else { *e.lock().unwrap() += 1; return };
        let p = Parser::create(record, &schema);
        let (Ok(pid), Ok(size)) = (p.try_parse::<u32>("PID"), p.try_parse::<u32>("size")) else { return };
        let mut m = t.lock().unwrap();
        let entry = m.entry((pid, record.event_id())).or_default();
        entry.0 += size as u64;
        entry.1 += 1;
    };
    let provider = Provider::by_guid("7dd42a49-5329-4832-8dfd-43d979153a88") // Microsoft-Windows-Kernel-Network
        .add_callback(cb)
        .build();
    let trace = UserTrace::new().named("WinWatchSpike".into()).enable(provider).start_and_process();
    let trace = match trace {
        Ok(t) => t,
        Err(err) => { println!("ETW start FAILED: {err:?} (needs admin?)"); return }
    };
    println!("ETW trace started, listening 20 s...");
    std::thread::sleep(Duration::from_secs(20));
    let _ = trace.stop();

    let m = totals.lock().unwrap();
    let mut by_pid: HashMap<u32, u64> = HashMap::new();
    let mut by_event: HashMap<u16, u64> = HashMap::new();
    for (&(pid, ev), &(bytes, _)) in m.iter() {
        *by_pid.entry(pid).or_default() += bytes;
        *by_event.entry(ev).or_default() += bytes;
    }
    println!("schema errors: {}", errors.lock().unwrap());
    println!("bytes per event id (10/11 = TCP v4 send/recv, 26/27 = TCP v6, 42/43 = UDP v4, 58/59 = UDP v6): {by_event:?}");
    let mut v: Vec<_> = by_pid.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    for (pid, bytes) in v.iter().take(10) { println!("  PID {pid:>6}: {:>10} bytes", bytes); }
}
