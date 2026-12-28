//! Live probe: pair with a daemon's Harness gateway and drive the app's own
//! connection and session reducer against it, with no Jcode Cloud account.
//!
//!   JCODE_PROBE_ORIGIN=https://my-mac.tailnet.ts.net:8443 \
//!   JCODE_PROBE_CODE=123456 \
//!   cargo run -p jcode-mobile-core --example direct_probe
//!
//! The pairing code is consumed; the token stays in memory and is never printed.
//! `JCODE_PROBE_PROMPT` overrides the prompt and `JCODE_PROBE_SLOW_PROMPT` the
//! prompt used to exercise stop and queueing (a provider that streams slowly).
//! `JCODE_PROBE_WAV` optionally transcribes a WAV on the paired daemon.
use jcode_mobile_core::{
    Account, direct,
    connection::{Config, Connection, Request},
    session::{ConnectionOutput, ConnectionPhase, LocalIntent, SessionState},
};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("set {key}"))
}

fn pump(rx: &Receiver<ConnectionOutput>, state: &mut SessionState, timeout: Duration, mut done: impl FnMut(&SessionState) -> bool) -> bool {
    let end = Instant::now() + timeout;
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(output) => {
                // Events the app's reducer does not model, named but never dumped (they can carry content).
                let dbg = format!("{output:?}");
                if let Some(name) = dbg.strip_prefix("Event(").and_then(|r| r.split([' ', '{', '(']).next()) {
                    if ["AskRequest", "PermissionRequest", "QueuedPrompts", "ModelSwitch", "UsageLimit", "SessionRecovery"].contains(&name) {
                        println!("EVENT {name}");
                    }
                }
                state.apply(output);
                if done(state) {
                    return true;
                }
            }
            Err(_) => break,
        }
    }
    false
}

fn last_assistant(state: &SessionState) -> String {
    state
        .transcript
        .iter()
        .rev()
        .find(|e| e.role == jcode_mobile_core::Role::Assistant)
        .map(|e| e.text.clone())
        .unwrap_or_default()
}

fn connect(account: &Account, resume: Option<String>) -> (Connection, Receiver<ConnectionOutput>, SessionState) {
    let mut config = Config::cloud(account.clone());
    config.max_reconnect_attempts = Some(1);
    let (conn, rx) = Connection::start_with_channel(config, resume);
    (conn, rx, SessionState::default())
}

fn main() {
    let started = Instant::now();
    let account = direct::pair(&env("JCODE_PROBE_ORIGIN"), &env("JCODE_PROBE_CODE"), "direct-probe").expect("pairing");
    println!("PAIR ok origin={} in {:?}", direct::origin(&account).unwrap(), started.elapsed());
    // A reused invite must be refused.
    match direct::pair(&env("JCODE_PROBE_ORIGIN"), &env("JCODE_PROBE_CODE"), "direct-probe") {
        Ok(_) => println!("PAIR reuse: UNEXPECTEDLY ACCEPTED"),
        Err(e) => println!("PAIR reuse refused: {e}"),
    }

    if let Some(path) = std::env::var_os("JCODE_PROBE_WAV") {
        use jcode_mobile_core::jcode_sdk::{ConnectOptions, JcodeClient};
        let client = JcodeClient::connect_paired_harness(
            direct::origin(&account).expect("direct origin"),
            &account.api_key,
            ConnectOptions { ensure_runtime: false, ..Default::default() },
        ).expect("transcription connection");
        let result = client.transcribe_audio(std::fs::read(path).expect("read WAV"), None)
            .expect("transcription response");
        assert!(!result.trim().is_empty(), "empty transcription");
        println!("TRANSCRIBE ok characters={}", result.chars().count());
    }

    if let Ok(attach) = std::env::var("JCODE_PROBE_ATTACH") {
        // Read-only: attach an existing session, list sessions, send nothing, create nothing.
        let (conn, rx, mut state) = connect(&account, Some(attach.clone()));
        let end = Instant::now() + Duration::from_secs(30);
        let (mut hello, mut attached) = (None, false);
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            let Ok(output) = rx.recv_timeout(left) else { break };
            if let ConnectionOutput::Event(jcode_mobile_core::ApiEvent::HelloOk { version, server, capabilities, .. }) = &output {
                hello = Some((*version, server.clone(), capabilities.clone()));
            }
            state.apply(output);
            attached = state.session_id.as_deref() == Some(attach.as_str()) && state.phase == ConnectionPhase::Connected;
            if (attached && hello.is_some() && state.history_loaded)
                || matches!(state.phase, ConnectionPhase::Failed { .. })
            {
                break;
            }
        }
        println!("ATTACH ok={attached} phase={:?} history_loaded={} history_entries={} processing={}", state.phase, state.history_loaded, state.transcript.len(), state.is_processing);
        if matches!(state.phase, ConnectionPhase::Failed { .. }) {
            conn.stop();
            return;
        }
        if let Some((major, server, caps)) = &hello {
            println!("HELLO api_major={major} server={server} capabilities={caps:?} app_pin_minor={}", jcode_mobile_core::jcode_sdk::api::API_VERSION_MINOR);
        } else {
            println!("HELLO none");
        }
        pump(&rx, &mut state, Duration::from_secs(3), |s| !s.available_models.is_empty());
        println!("MODELS count={} routes={} current={:?}", state.available_models.len(), state.routes.len(), state.model_name);
        conn.send(|id| Request::ListSessions { id });
        let listed = pump(&rx, &mut state, Duration::from_secs(10), |s| !s.session_list.is_empty());
        println!("LIST ok={listed} total={} contains_attached={}", state.session_list.len(), state.session_list.iter().any(|x| x.session_id == attach));
        conn.stop();
        println!("DONE read-only in {:?}", started.elapsed());
        return;
    }
    let (conn, rx, mut state) = connect(&account, None);
    let t = Instant::now();
    assert!(
        pump(&rx, &mut state, Duration::from_secs(30), |s| s.session_id.is_some() && s.phase == ConnectionPhase::Connected),
        "never attached, phase={:?}",
        state.phase
    );
    let sid = state.session_id.clone().unwrap();
    println!("CONNECT ok session={sid} in {:?} server={:?} routes={}", t.elapsed(), state.server_version, state.routes.len());
    // Catalog and runtime info arrive as pushes after attach.
    pump(&rx, &mut state, Duration::from_secs(3), |s| !s.available_models.is_empty() && s.model_name.is_some());
    println!(
        "MODELS count={} routes={} current={:?} provider={:?} effort={:?}",
        state.available_models.len(),
        state.routes.len(),
        state.model_name,
        state.provider_name,
        state.reasoning_effort
    );
    if !state.available_models.is_empty() {
        println!("MODELS list={:?}", state.available_models.iter().take(6).collect::<Vec<_>>());
    }

    // Picker: select an available route with the spec the app builds for it.
    let route = state.routes.iter().find(|r| r.available && r.model == "fake-slow").cloned();
    match route {
        Some(route) => {
            let spec = jcode_mobile_core::routes::route_spec(&route);
            conn.send(|id| Request::SetModel { id, model: spec.clone() });
            let switched = pump(&rx, &mut state, Duration::from_secs(10), |s| s.model_name.as_deref() == Some("fake-slow"));
            println!("PICKER spec={spec} switched={switched} model={:?} provider={:?}", state.model_name, state.provider_name);
        }
        None => println!("PICKER no available fake-slow route; routes={:?}", state.routes.iter().filter(|r| r.available).map(|r| format!("{}|{}|{}", r.model, r.provider, r.api_method)).take(5).collect::<Vec<_>>()),
    }
    conn.send(|id| Request::ListSessions { id });
    let listed = pump(&rx, &mut state, Duration::from_secs(10), |s| s.session_list.iter().any(|x| x.session_id == sid));
    println!("LIST contains new session: {listed} (total {})", state.session_list.len());

    let prompt = std::env::var("JCODE_PROBE_PROMPT").unwrap_or_else(|_| "Reply with the single word pong.".into());
    state.apply_intent(LocalIntent::UserSentMessage(prompt.clone()));
    conn.send(|id| Request::Message { id, content: prompt });
    let t = Instant::now();
    let mut first = None;
    let finished = pump(&rx, &mut state, Duration::from_secs(60), |s| {
        if first.is_none() && !last_assistant(s).is_empty() {
            first = Some(t.elapsed());
        }
        first.is_some() && !s.is_processing
    });
    println!("STREAM finished={finished} first_text={first:?} total={:?} text={:?}", t.elapsed(), last_assistant(&state));

    if let Ok(slow) = std::env::var("JCODE_PROBE_SLOW_PROMPT") {
        // Stop: cancel mid-stream and require the turn to end promptly.
        state.apply_intent(LocalIntent::UserSentMessage(slow.clone()));
        conn.send(|id| Request::Message { id, content: slow.clone() });
        let streaming = pump(&rx, &mut state, Duration::from_secs(30), |s| s.is_processing && !last_assistant(s).is_empty());
        println!("STOP precondition streaming={streaming}");
        let t = Instant::now();
        conn.send(|id| Request::Cancel { id });
        let stopped = pump(&rx, &mut state, Duration::from_secs(15), |s| !s.is_processing);
        println!("STOP acknowledged={stopped} in {:?}", t.elapsed());

        // Queue: send while a turn runs and see what the reducer shows.
        state.apply_intent(LocalIntent::UserSentMessage(slow.clone()));
        conn.send(|id| Request::Message { id, content: slow.clone() });
        let busy = pump(&rx, &mut state, Duration::from_secs(30), |s| s.is_processing);
        // The app queues a prompt typed during a turn as a soft interrupt.
        state.apply_intent(LocalIntent::UserQueuedInterrupt("queued follow-up".into()));
        conn.send(|id| Request::SoftInterrupt { id, content: "queued follow-up".into(), urgent: false });
        pump(&rx, &mut state, Duration::from_secs(3), |_| false);
        let queued = state.transcript.iter().filter(|e| e.is_queued).count();
        println!("QUEUE busy={busy} queued_entries={queued} pending_interrupts={:?} banner={:?}", state.pending_interrupts, state.error_banner);
        // Let the turn finish: the queued prompt must run as its own turn.
        let drained = pump(&rx, &mut state, Duration::from_secs(40), |s| !s.is_processing && !s.transcript.iter().any(|e| e.is_queued));
        let queued_after = state.transcript.iter().filter(|e| e.is_queued).count();
        println!("QUEUE drained={drained} queued_after={queued_after} entries={}", state.transcript.len());
        conn.send(|id| Request::Cancel { id });
        pump(&rx, &mut state, Duration::from_secs(20), |s| !s.is_processing);
    }

    let mut conn = conn;
    if let Ok(ask) = std::env::var("JCODE_PROBE_ASK_PROMPT") {
        use jcode_mobile_core::jcode_sdk::{AskAnswer, AskResponse};
        // 1. The card arrives and the turn parks on it.
        state.apply_intent(LocalIntent::UserSentMessage(ask.clone()));
        conn.send(|id| Request::Message { id, content: ask.clone() });
        let carded = pump(&rx, &mut state, Duration::from_secs(20), |s| !s.pending_asks.is_empty());
        println!("ASK card={carded} approval={:?} questions={}", state.pending_asks.first().map(|a| a.approval), state.pending_asks.first().map_or(0, |a| a.questions.len()));
        // 2. A reconnect replays it (the phone leaving and returning).
        conn.stop();
        let (c2, r2, mut s2) = connect(&account, Some(sid.clone()));
        let replayed = pump(&r2, &mut s2, Duration::from_secs(20), |s| !s.pending_asks.is_empty());
        println!("ASK replay_after_reconnect={replayed} processing={}", s2.is_processing);
        // 3. A typed/selected answer unparks the turn.
        if let Some(a) = s2.pending_asks.first().cloned() {
            let selected = a.questions.first().and_then(|q| q.options.first())
                .map(|option| option.label.clone()).into_iter().collect();
            let other = a.questions.first().filter(|q| q.allow_other).map(|_| "typed note".into());
            let answer = AskAnswer { selected, other, ..Default::default() };
            s2.apply_intent(LocalIntent::AskAnswered(a.request_id.clone()));
            c2.send(|id| Request::AnswerAsk { id, request_id: a.request_id, response: AskResponse { answers: Some(vec![answer]), revision: a.revision, ..Default::default() } });
        }
        let t = Instant::now();
        let resumed = pump(&r2, &mut s2, Duration::from_secs(30), |s| {
            !s.is_processing && s.pending_asks.is_empty() && s.transcript.iter().any(|entry| {
                entry.tool_calls.iter().any(|tool| tool.name == "ask" && tool.status == jcode_mobile_core::ToolStatus::Succeeded)
            })
        });
        let tool = s2.transcript.iter().flat_map(|e| e.tool_calls.iter()).find(|t| t.name == "ask").map(|t| (format!("{:?}", t.status), t.output.chars().take(120).collect::<String>()));
        println!("ASK answered turn_resumed={resumed} in {:?} tool={tool:?}", t.elapsed());
        // 4. Declining also unparks it.
        s2.apply_intent(LocalIntent::UserSentMessage(ask.clone()));
        c2.send(|id| Request::Message { id, content: ask });
        let carded = pump(&r2, &mut s2, Duration::from_secs(20), |s| !s.pending_asks.is_empty());
        if let Some(a) = s2.pending_asks.first().cloned() {
            c2.send(|id| Request::AnswerAsk { id, request_id: a.request_id, response: AskResponse { revision: a.revision, ..Default::default() } });
        }
        let t = Instant::now();
        let done = pump(&r2, &mut s2, Duration::from_secs(30), |s| s.pending_asks.is_empty() && !s.is_processing);
        let tool = s2.transcript.iter().rev().flat_map(|e| e.tool_calls.iter()).find(|t| t.name == "ask").map(|t| t.output.chars().take(80).collect::<String>());
        println!("ASK decline card={carded} unparked={done} in {:?} tool={tool:?}", t.elapsed());
        conn = c2;
    }

    // Reopen: a second connection resuming the same session must show its history.
    conn.stop();
    let (conn2, rx2, mut state2) = connect(&account, Some(sid.clone()));
    let reopened = pump(&rx2, &mut state2, Duration::from_secs(30), |s| s.session_id.as_deref() == Some(sid.as_str()) && !s.transcript.is_empty());
    println!("REOPEN ok={reopened} entries={}", state2.transcript.len());
    conn2.stop();
    // Revoked device: `JCODE_PROBE_REVOKE_BIN` is a jcode binary, run with the daemon's JCODE_HOME.
    if let Ok(bin) = std::env::var("JCODE_PROBE_REVOKE_BIN") {
        let status = std::process::Command::new(bin).args(["pair", "--revoke", "direct-probe"]).status().expect("revoke");
        let (c3, r3, mut s3) = connect(&account, None);
        let failed = pump(&r3, &mut s3, Duration::from_secs(60), |s| matches!(s.phase, ConnectionPhase::Failed { .. }));
        println!("REVOKED cli_ok={} failed={failed} phase={:?}", status.success(), s3.phase);
        c3.stop();
    }
    println!("DONE in {:?}", started.elapsed());
}
