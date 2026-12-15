//! Cards for the questions a session is blocked on: the `ask` tool and tool
//! approvals (for example MCP calls). The daemon never answers for the user,
//! so an unanswered card parks the turn until it is answered, declined, or the
//! turn is stopped.
use super::*;
use crate::haptics::{self, Haptic};
use jcode_mobile_core::jcode_sdk::{AskAnswer, AskResponse};

/// Progress through the questions of the card on screen.
#[derive(Default)]
pub(super) struct AskDraft {
    request_id: Option<String>,
    revision: Option<u64>,
    step: usize,
    answers: Vec<AskAnswer>,
    picked: Vec<String>,
}

/// A lone single-choice question with no free text is answered by one tap.
fn answers_on_tap(questions: &[jcode_mobile_core::jcode_sdk::AskQuestion]) -> bool {
    matches!(questions, [q] if !q.multi_select && !q.allow_other)
}

impl MobileApp {
    fn ask_answer(&mut self, answers: Option<Vec<AskAnswer>>, cx: &mut Context<Self>) {
        let Some(request_id) = self.ask_draft.request_id.take() else { return };
        let revision = self.ask_draft.revision;
        self.ask_draft = AskDraft::default();
        self.ask_other.update(cx, |input, cx| input.set_text("", cx));
        self.session.apply_intent(LocalIntent::AskAnswered(request_id.clone()));
        self.send(|id| Request::AnswerAsk { id, request_id, response: AskResponse { answers, revision, ..Default::default() } });
        cx.notify();
    }

    /// Record the current question's answer and move on, or send them all.
    pub(super) fn ask_advance(&mut self, skip: bool, cx: &mut Context<Self>) {
        let Some(ask) = self.session.pending_asks.first() else { return };
        let total = ask.questions.len();
        let other = self.ask_other.read(cx).text().trim().to_string();
        let mut answer = AskAnswer::default();
        if !skip {
            answer.selected = std::mem::take(&mut self.ask_draft.picked);
            answer.other = (!other.is_empty()).then_some(other);
            if answer.selected.is_empty() && answer.other.is_none() {
                return;
            }
        }
        self.ask_draft.picked.clear();
        self.ask_draft.answers.push(answer);
        self.ask_other.update(cx, |input, cx| input.set_text("", cx));
        haptics::play(Haptic::Light);
        if self.ask_draft.answers.len() >= total {
            let answers = std::mem::take(&mut self.ask_draft.answers);
            self.ask_answer(Some(answers), cx);
        } else {
            self.ask_draft.step += 1;
            cx.notify();
        }
    }

    pub(super) fn ask_pick(&mut self, label: &str, multi: bool, cx: &mut Context<Self>) {
        let picked = &mut self.ask_draft.picked;
        if multi {
            match picked.iter().position(|p| p == label) {
                Some(i) => drop(picked.remove(i)),
                None => picked.push(label.to_string()),
            }
        } else {
            *picked = vec![label.to_string()];
        }
        let tap = self.session.pending_asks.first().is_some_and(|a| answers_on_tap(&a.questions));
        if tap {
            self.ask_advance(false, cx);
        } else {
            haptics::play(Haptic::Light);
            cx.notify();
        }
    }

    #[cfg(all(target_os = "android", debug_assertions))]
    pub(super) fn ask_decline(&mut self, cx: &mut Context<Self>) {
        self.ask_answer(None, cx);
    }

    pub(super) fn render_ask_card(&mut self, t: &Theme, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let ask = self.session.pending_asks.first()?.clone();
        if self.ask_draft.request_id.as_deref() != Some(ask.request_id.as_str())
            || self.ask_draft.revision != ask.revision
        {
            // A new card outranks the composer: give its choices the room the keyboard held.
            window.blur(cx);
            window.dismiss_virtual_keyboard();
            self.ask_draft = AskDraft { request_id: Some(ask.request_id.clone()), revision: ask.revision, ..Default::default() };
        }
        let step = self.ask_draft.step.min(ask.questions.len().saturating_sub(1));
        let question = ask.questions.get(step)?.clone();
        let total = ask.questions.len();
        let heading = match (ask.approval, question.header.as_deref()) {
            (true, _) => "Approval needed".to_string(),
            (false, Some(h)) if !h.trim().is_empty() => h.to_string(),
            _ => "Question".to_string(),
        };
        let multi = question.multi_select;
        let ready = !self.ask_draft.picked.is_empty() || !self.ask_other.read(cx).text().trim().is_empty();
        let last = step + 1 >= total;
        let options = question.options.iter().enumerate().map(|(i, option)| {
            let on = self.ask_draft.picked.contains(&option.label);
            let name = option.label.clone();
            let glyph = match (multi, on) {
                (true, true) => "☑",
                (true, false) => "☐",
                (false, true) => "●",
                (false, false) => "○",
            };
            div()
                .id(("ask-option", i))
                .debug_selector(move || format!("ask-option-{i}"))
                .a11y_button(option.label.clone())
                .w_full()
                .min_w_0()
                .flex()
                .items_start()
                .gap(px(10.))
                .px(px(12.))
                .py(px(10.))
                .rounded(px(10.))
                .border_1()
                .border_color(if on { t.border_focus } else { t.border })
                .bg(if on { t.surface_elevated } else { t.background })
                .cursor_pointer()
                .active(|s| s.opacity(0.85))
                .child(crate::icons::glyph(glyph, if on { t.accent } else { t.text_muted }, 14.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(label(option.label.clone(), t.text_strong, 14.).w_full().whitespace_normal())
                        .when_some(option.description.clone().filter(|d| !d.trim().is_empty()), |d, text| {
                            d.child(label(text, t.text_secondary, 12.).w_full().whitespace_normal())
                        }),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    window.dismiss_virtual_keyboard();
                    this.ask_pick(&name, multi, cx)
                }))
        });
        Some(
            div()
                .id("ask-card")
                .debug_selector(|| "ask-card".into())
                .w_full()
                // Never more than 60% of the screen; the question scrolls inside, the buttons stay put.
                .max_h(gpui::relative(0.6))
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(10.))
                .px(px(14.))
                .py(px(12.))
                .bg(t.surface)
                .border_t_1()
                .border_color(t.border_focus)
                .child(
                    div()
                        .id("ask-scroll")
                        .debug_selector(|| "ask-scroll".into())
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(label(heading, t.accent, 12.))
                        .when(total > 1, |d| d.child(label(format!("{} of {total}", step + 1), t.text_muted, 12.))),
                )
                .child(label(question.question.clone(), t.text_strong, 15.).w_full().whitespace_normal())
                .when(multi, |d| d.child(label("Choose any that apply", t.text_muted, 11.)))
                .children(options)
                .when(question.allow_other, |d| {
                    d.child(div().id("ask-other").debug_selector(|| "ask-other".into()).w_full().child(self.ask_other.clone()))
                })
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .gap(px(8.))
                        .when(!ask.approval && !answers_on_tap(&ask.questions), |d| {
                            d.child(
                                outline_button("ask-skip", "Skip", true, t)
                                    .a11y_text_button()
                                    .on_click(cx.listener(|this, _, _, cx| this.ask_advance(true, cx))),
                            )
                            .child(
                                outline_button("ask-next", if last { "Send answers" } else { "Next" }, ready, t)
                                    .a11y_text_button()
                                    .on_click(cx.listener(|this, _, _, cx| this.ask_advance(false, cx))),
                            )
                        })
                        .child(
                            outline_button("ask-decline", if ask.approval { "Deny" } else { "Decline" }, true, t)
                                .a11y_text_button()
                                .text_color(t.error)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    haptics::play(Haptic::Rigid);
                                    this.ask_answer(None, cx)
                                })),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::navigation_coverage::{draw, mount, tap};
    use super::*;
    use gpui::TestAppContext;
    use jcode_mobile_core::ApiEvent;

    fn ask(app: &mut MobileApp, request: &str, kind: &str, question: serde_json::Value) {
        let event: ApiEvent = serde_json::from_value(serde_json::json!({
            "ev": "ask_request", "session_id": "s", "request_id": request, "tool_call_id": format!("call-{request}"),
            "kind": kind, "questions": [question],
        }))
        .unwrap();
        app.session.apply(ConnectionOutput::Event(event));
    }

    #[gpui::test]
    fn an_approval_is_answered_by_one_tap_and_the_card_goes_away(cx: &mut TestAppContext) {
        let (view, cx) = mount(cx);
        view.update(cx, |app, cx| {
            ask(app, "ask-1", "mcp_approval", serde_json::json!({"question": "Allow tool?", "options": [{"label": "Allow once"}, {"label": "Deny"}]}));
            cx.notify();
        });
        draw(cx);
        assert!(cx.debug_bounds("ask-card").is_some());
        assert!(cx.debug_bounds("ask-next").is_none(), "an approval has no multi-step controls");
        tap(cx, "ask-option-0");
        draw(cx);
        assert!(cx.debug_bounds("ask-card").is_none());
        view.read_with(cx, |app, _| assert!(app.session.pending_asks.is_empty()));
    }

    #[gpui::test]
    fn a_question_with_typed_answer_needs_a_choice_or_text_before_it_can_be_sent(cx: &mut TestAppContext) {
        let (view, cx) = mount(cx);
        view.update(cx, |app, cx| {
            ask(app, "ask-2", "question", serde_json::json!({"question": "Which?", "options": [{"label": "A"}, {"label": "B"}], "allow_other": true}));
            cx.notify();
        });
        draw(cx);
        assert!(cx.debug_bounds("ask-other").is_some());
        tap(cx, "ask-next");
        view.read_with(cx, |app, _| assert_eq!(app.session.pending_asks.len(), 1, "an empty answer must not be sent"));
        view.update(cx, |app, cx| app.ask_other.update(cx, |input, cx| input.set_text("something else", cx)));
        tap(cx, "ask-next");
        draw(cx);
        assert!(cx.debug_bounds("ask-card").is_none());
    }

    #[gpui::test]
    fn declining_clears_the_card(cx: &mut TestAppContext) {
        let (view, cx) = mount(cx);
        view.update(cx, |app, cx| {
            ask(app, "ask-3", "question", serde_json::json!({"question": "Which?", "options": [{"label": "A"}, {"label": "B"}]}));
            cx.notify();
        });
        tap(cx, "ask-decline");
        draw(cx);
        assert!(cx.debug_bounds("ask-card").is_none());
    }

    #[gpui::test]
    fn the_sign_in_screen_offers_a_direct_pairing_form_and_clears_the_invite(cx: &mut TestAppContext) {
        let (view, cx) = mount(cx);
        view.update(cx, |app, cx| {
            app.account = None;
            app.screen = Screen::SignIn;
            cx.notify();
        });
        draw(cx);
        assert!(cx.debug_bounds("google").is_some());
        assert!(cx.debug_bounds("direct-origin-input").is_none());
        tap(cx, "toggle-direct");
        assert!(cx.debug_bounds("direct-origin-input").is_some());
        assert!(cx.debug_bounds("direct-code-input").is_some());
        assert!(cx.debug_bounds("submit-direct-pair").is_some());
        assert!(cx.debug_bounds("google").is_none(), "cloud sign-in is hidden while pairing directly");
        view.update(cx, |app, cx| {
            app.direct_code.update(cx, |input, cx| input.set_text("123456", cx));
            let generation = app.begin_auth();
            app.complete_direct_pair(generation, Err("Could not reach pairing gateway".into()), cx);
            assert!(app.sign_in_error.as_deref().is_some_and(|e| e.contains("Could not reach")));
            assert!(app.direct_code.read(cx).text().is_empty(), "a spent or failed invite must not stay on screen");
            assert!(app.account.is_none());
        });
    }
}
