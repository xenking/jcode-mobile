//! Device-test hook. Debug Android builds only (never compiled into release), enabled only
//! when the launching intent carries `jcode_e2e`. Java supplies the app's own external files
//! directory (readable by `adb`, not by other apps). The test driver writes `e2e_cmd.json`
//! and reads `e2e_state.json`; the state holds app state the screen is rendered from, never
//! credentials. Commands call the same methods the touch handlers call.
use super::*;
use std::path::PathBuf;
use std::time::Duration;

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

impl MobileApp {
    pub(super) fn start_e2e(&mut self, dir: PathBuf, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut last_seq = 0u64;
            let mut frame = 0u64;
            loop {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                frame += 1;
                if this.update(cx, |this, cx| this.e2e_tick(&dir, &mut last_seq, frame, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn e2e_tick(&mut self, dir: &std::path::Path, last_seq: &mut u64, frame: u64, cx: &mut Context<Self>) {
        if let Ok(text) = std::fs::read_to_string(dir.join("e2e_cmd.json"))
            && let Ok(cmd) = serde_json::from_str::<serde_json::Value>(&text)
            && let Some(seq) = cmd["seq"].as_u64()
            && seq > *last_seq
        {
            *last_seq = seq;
            self.e2e_command(&cmd, cx);
        }
        let state = self.e2e_state(*last_seq, frame, cx);
        let tmp = dir.join("e2e_state.json.tmp");
        if std::fs::write(&tmp, state.to_string()).is_ok() {
            let _ = std::fs::rename(tmp, dir.join("e2e_state.json"));
        }
    }

    fn e2e_command(&mut self, cmd: &serde_json::Value, cx: &mut Context<Self>) {
        let text = |key: &str| cmd[key].as_str().unwrap_or_default().to_string();
        match cmd["cmd"].as_str().unwrap_or_default() {
            "pair" => {
                self.direct_form = true;
                self.direct_origin.update(cx, |i, cx| i.set_text(&text("origin"), cx));
                self.direct_code.update(cx, |i, cx| i.set_text(&text("code"), cx));
                self.direct_pair(cx);
            }
            "open_session" => {
                let wanted = text("title_contains");
                let id = self.session.session_list.iter().find(|s| s.title.as_deref().is_some_and(|t| t.contains(&wanted))).map(|s| s.session_id.clone());
                if let Some(id) = id {
                    self.drawer_open_session(id, cx);
                }
            }
            "new_session" => self.new_tab(cx),
            "send" => {
                self.composer.update(cx, |i, cx| i.set_text(&text("text"), cx));
                self.send_draft(cx);
            }
            "stop" => self.cancel(cx),
            "ask_pick" => {
                let label = self.session.pending_asks.first().and_then(|a| a.questions.first()).and_then(|q| q.options.get(cmd["index"].as_u64().unwrap_or(0) as usize)).map(|o| o.label.clone());
                if let Some(label) = label {
                    let multi = self.session.pending_asks.first().and_then(|a| a.questions.first()).is_some_and(|q| q.multi_select);
                    self.ask_pick(&label, multi, cx);
                    // A question that takes free text or several answers is sent with its button.
                    if !self.session.pending_asks.is_empty() {
                        self.ask_advance(false, cx);
                    }
                }
            }
            "ask_decline" => self.ask_decline(cx),
            "voice_toggle" => self.toggle_voice(cx),
            "reconnect" => self.reconnect(cx),
            _ => {}
        }
        cx.notify();
    }

    fn e2e_state(&self, seq: u64, frame: u64, cx: &gpui::App) -> serde_json::Value {
        let s = &self.session;
        let transcript: Vec<_> = s
            .transcript
            .iter()
            .rev()
            .take(12)
            .rev()
            .map(|e| serde_json::json!({
                "role": format!("{:?}", e.role),
                "text": clip(&e.text, 160),
                "tools": e.tool_calls.iter().map(|t| format!("{}:{:?}", t.name, t.status)).collect::<Vec<_>>(),
                "queued": e.is_queued,
                "streaming": e.is_streaming,
            }))
            .collect();
        let asks: Vec<_> = s
            .pending_asks
            .iter()
            .map(|a| serde_json::json!({
                "approval": a.approval,
                "questions": a.questions.iter().map(|q| serde_json::json!({
                    "question": clip(&q.question, 120),
                    "options": q.options.iter().map(|o| o.label.clone()).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            }))
            .collect();
        serde_json::json!({
            "frame": frame,
            "acked_seq": seq,
            "signed_in": self.account.is_some(),
            "direct": self.account.as_ref().is_some_and(direct::is_direct),
            "screen": match self.screen { Screen::SignIn => "sign_in", Screen::Chat => "chat", Screen::Settings => "settings" },
            "sign_in_error": self.sign_in_error.clone(),
            "phase": format!("{:?}", s.phase),
            "session_id_present": s.session_id.is_some(),
            "history_loaded": s.history_loaded,
            "processing": s.is_processing,
            "tabs": self.tab_order.len(),
            "session_list": s.session_list.iter().map(|i| i.title.clone().unwrap_or_default()).take(40).collect::<Vec<_>>(),
            "session_count": s.session_list.len(),
            "transcript_len": s.transcript.len(),
            "transcript": transcript,
            "asks": asks,
            "composer": self.composer.read(cx).text().to_string(),
            "voice": {
                "recording": self.voice.recording.is_some(),
                "busy": self.voice.busy,
                "starting": self.voice.starting,
                "error": self.voice.error_text(),
            },
            "error_banner": s.error_banner.clone(),
            "capabilities": s.capabilities.clone(),
            "models": s.available_models.len(),
        })
    }
}
