//! Per-process network bytes from ETW Microsoft-Windows-Kernel-Network (SPIKE_RESULTS row d). Admin only.
#![allow(non_snake_case, non_camel_case_types)] // WMI class and field names
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use ferrisetw::parser::Parser;
use ferrisetw::provider::Provider;
use ferrisetw::schema_locator::SchemaLocator;
use ferrisetw::trace::{UserTrace, stop_trace_by_name};
use ferrisetw::EventRecord;
use serde::Deserialize;
use winwatch_core::NetSample;
use wmi::WMIConnection;

use crate::Result;

const SESSION: &str = "WinWatch-Net";
// TCP v4/v6 and UDP v4/v6 send and receive. Other ids (e.g. 18) repeat the same bytes, so counting them doubles traffic.
const SEND: [u16; 4] = [10, 26, 42, 58];
const RECV: [u16; 4] = [11, 27, 43, 59];

type Totals = Arc<Mutex<HashMap<u32, (u64, u64)>>>; // pid -> (bytes_in, bytes_out)

/// A running ETW session. Dropping it stops the session.
pub struct NetTrace {
    totals: Totals,
    _trace: UserTrace,
}

impl NetTrace {
    /// Stops our ETW session even without the NetTrace value (used right before process::exit).
    pub fn stop_any() {
        let _ = stop_trace_by_name(SESSION);
    }

    pub fn start() -> Result<Self> {
        let totals: Totals = Arc::default();
        let t = totals.clone();
        let cb = move |r: &EventRecord, l: &SchemaLocator| {
            let id = r.event_id();
            let out = SEND.contains(&id);
            if !out && !RECV.contains(&id) {
                return;
            }
            let Ok(schema) = l.event_schema(r) else { return };
            let p = Parser::create(r, &schema);
            let (Ok(pid), Ok(size)) = (p.try_parse::<u32>("PID"), p.try_parse::<u32>("size")) else { return };
            if let Ok(mut m) = t.lock() {
                let e = m.entry(pid).or_default();
                if out { e.1 += size as u64 } else { e.0 += size as u64 }
            }
        };
        let provider = Provider::by_guid("7dd42a49-5329-4832-8dfd-43d979153a88").add_callback(cb).build();
        let _ = stop_trace_by_name(SESSION); // a session left by a crashed run would block the name
        let trace = UserTrace::new().named(SESSION.into()).enable(provider).start_and_process().map_err(|e| format!("{e:?}"))?;
        Ok(Self { totals, _trace: trace })
    }

    /// Bytes per process since the last call, with process and service names (one WMI connection, two queries).
    pub fn take(&self) -> Vec<NetSample> {
        let m = std::mem::take(&mut *self.totals.lock().unwrap_or_else(|e| e.into_inner()));
        if m.is_empty() {
            return Vec::new();
        }
        let (procs, svcs) = names();
        let mut v: Vec<NetSample> = m
            .into_iter()
            .map(|(pid, (i, o))| NetSample {
                pid,
                process: procs.get(&pid).cloned().unwrap_or_default(), // empty = process already exited
                services: svcs.get(&pid).map(|s| s.join(",")).unwrap_or_default(),
                bytes_in: i as i64,
                bytes_out: o as i64,
            })
            .collect();
        v.sort_by_key(|n| -(n.bytes_in + n.bytes_out));
        v
    }
}

#[derive(Deserialize)]
struct Win32_Process {
    ProcessId: u32,
    Name: String,
}

#[derive(Deserialize)]
struct Win32_Service {
    ProcessId: u32,
    Name: String,
}

/// pid -> process name, pid -> running services. Empty maps if WMI fails: bytes are still worth keeping.
fn names() -> (HashMap<u32, String>, HashMap<u32, Vec<String>>) {
    let Ok(con) = WMIConnection::new() else { return Default::default() };
    let procs = con.raw_query::<Win32_Process>("SELECT ProcessId, Name FROM Win32_Process").unwrap_or_default();
    let svcs = con.raw_query::<Win32_Service>("SELECT ProcessId, Name FROM Win32_Service WHERE State='Running'").unwrap_or_default();
    let mut by_pid: HashMap<u32, Vec<String>> = HashMap::new();
    for s in svcs {
        by_pid.entry(s.ProcessId).or_default().push(s.Name);
    }
    (procs.into_iter().map(|p| (p.ProcessId, p.Name)).collect(), by_pid)
}
