//! Read-only session-open timing against a paired Harness gateway: attaches each listed
//! session with the app's own `Connection`, sends nothing, and prints when attach and
//! history arrived, how big the history frame was, and how much memory the client used.
//!
//!   JCODE_PROBE_ORIGIN=https://host:8443 JCODE_PROBE_CODE=... \
//!   JCODE_PROBE_SESSIONS=id1,id2 cargo run --release -p jcode-mobile-core --example attach_timing
//!
//! Ids are never printed (only their position in the list). The pairing code is consumed.
use jcode_mobile_core::{
    ApiEvent, direct,
    connection::{Config, Connection},
    session::{ConnectionOutput, ConnectionPhase, SessionState},
};
use std::time::{Duration, Instant};

fn rss_mb() -> f64 {
    // ru_maxrss is bytes on macOS and kilobytes on Linux/Android.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) };
    let raw = usage.ru_maxrss as f64;
    if cfg!(target_os = "macos") { raw / 1048576.0 } else { raw / 1024.0 }
}

fn main() {
    let origin = std::env::var("JCODE_PROBE_ORIGIN").expect("JCODE_PROBE_ORIGIN");
    let code = std::env::var("JCODE_PROBE_CODE").expect("JCODE_PROBE_CODE");
    let sessions: Vec<String> = std::env::var("JCODE_PROBE_SESSIONS").unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(str::to_owned).collect();
    let wait = Duration::from_secs(std::env::var("JCODE_PROBE_WAIT_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(90));
    let account = direct::pair(&origin, &code, "attach-timing").expect("pairing");
    println!("PAIR ok");
    for (n, sid) in sessions.iter().enumerate() {
        let mut config = Config::cloud(account.clone());
        config.max_reconnect_attempts = Some(1);
        let started = Instant::now();
        let (conn, rx) = Connection::start_with_channel(config, Some(sid.clone()));
        let mut state = SessionState::default();
        let (mut t_attached, mut t_history, mut t_first, mut bytes, mut msgs, mut images) = (None, None, None, 0usize, 0usize, 0usize);
        let mut events = 0usize;
        let mut phases: Vec<String> = Vec::new();
        let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
        while let Some(left) = wait.checked_sub(started.elapsed()) {
            let Ok(output) = rx.recv_timeout(left) else { break };
            events += 1;
            if let ConnectionOutput::Event(event) = &output {
                let kind = serde_json::to_value(event).ok().and_then(|v| v.get("ev").and_then(|k| k.as_str().map(str::to_owned))).unwrap_or_else(|| "?".into());
                *kinds.entry(kind).or_default() += 1;
                match event {
                    ApiEvent::Attached { .. } if t_attached.is_none() => t_attached = Some(started.elapsed()),
                    ApiEvent::History { messages, images: imgs, .. } => {
                        t_history = Some(started.elapsed());
                        msgs = messages.len();
                        images = imgs.len();
                        bytes = serde_json::to_vec(event).map(|v| v.len()).unwrap_or(0);
                    }
                    _ => {}
                }
            }
            if let ConnectionOutput::Phase(phase) = &output {
                phases.push(format!("{phase:?}"));
            }
            state.apply(output);
            if t_first.is_none() && !state.transcript.is_empty() {
                t_first = Some(started.elapsed());
            }
            if t_history.is_some() && state.phase == ConnectionPhase::Connected {
                break;
            }
        }
        println!(
            "SESSION #{n}: attached={:?} history={:?} first_content={:?} msgs={msgs} images={images} history_json={:.2}MB transcript_entries={} phase={:?} events={events} rss_peak={:.0}MB",
            t_attached, t_history, t_first, bytes as f64 / 1048576.0, state.transcript.len(), state.phase, rss_mb()
        );
        println!("  event kinds: {kinds:?}");
        phases.dedup();
        println!("  phases ({}): {:?} banner={:?}", phases.len(), phases.iter().take(6).collect::<Vec<_>>(), state.error_banner);
        conn.stop();
    }
}
