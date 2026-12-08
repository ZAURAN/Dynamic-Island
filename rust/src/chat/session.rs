//! One conversation with one CLI: transcript, the CLI session id to resume, the turn in progress (C# `ChatSession`),
//! and the split of an answer into prose and fenced code (C# `ChatBlocks`). UI thread only.

use super::ChatEvent;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMessage {
    pub from_user: bool,
    pub text: String,
}

#[derive(Debug, Default)]
pub struct ChatSession {
    messages: Vec<ChatMessage>,
    saw_delta: bool,
    /// CLI session id from the last run (`--resume` / `exec resume`); None = the next question starts anew.
    pub session_id: Option<String>,
    pub busy: bool,
    pub error: Option<String>,
}

impl ChatSession {
    pub fn messages(&self) -> &[ChatMessage] {
        &self.messages
    }

    fn answer(&mut self) -> Option<&mut ChatMessage> {
        if !self.busy {
            return None;
        }
        self.messages.last_mut().filter(|m| !m.from_user)
    }

    /// Adds the question and an empty answer; returns the session id to resume (None = new conversation).
    pub fn begin(&mut self, question: &str) -> Option<String> {
        self.error = None;
        self.saw_delta = false;
        self.messages.push(ChatMessage { from_user: true, text: question.into() });
        self.messages.push(ChatMessage { from_user: false, text: String::new() });
        self.busy = true;
        self.session_id.clone()
    }

    /// Applies one event of the running turn. Returns the question to put back into the input when the turn failed
    /// before anything was printed (the turn is then dropped from the transcript).
    pub fn apply(&mut self, e: ChatEvent) -> Option<String> {
        match e {
            ChatEvent::SessionStarted(id) => self.session_id = Some(id),
            ChatEvent::TextDelta(t) => {
                if let Some(a) = self.answer() {
                    a.text.push_str(&t);
                    self.saw_delta = true;
                }
            }
            ChatEvent::TextReplace(t) => {
                let saw = self.saw_delta;
                if let Some(a) = self.answer().filter(|_| !saw) {
                    a.text = t;
                }
            }
            ChatEvent::Completed(final_text) => {
                if let Some(a) = self.answer() {
                    if let Some(f) = final_text.filter(|_| a.text.is_empty()) {
                        a.text = f;
                    }
                    self.busy = false;
                }
            }
            ChatEvent::Failed(m) => {
                self.error = Some(m);
                return self.end_turn();
            }
        }
        None
    }

    /// «Стоп»: keeps what was printed; returns the question back if nothing was.
    pub fn stop(&mut self) -> Option<String> {
        self.end_turn()
    }

    /// «Новый чат».
    pub fn reset(&mut self) {
        self.messages.clear();
        self.session_id = None;
        self.busy = false;
        self.error = None;
    }

    fn end_turn(&mut self) -> Option<String> {
        let empty = self.answer().map(|a| a.text.is_empty());
        self.busy = false;
        if empty != Some(true) {
            return None;
        }
        self.messages.pop();
        self.messages.pop().map(|q| q.text)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatBlock {
    pub code: bool,
    pub text: String,
    pub language: Option<String>,
}

/// Splits an answer into prose and ``` fenced code blocks (an unclosed fence — still streaming — runs to the end).
pub fn split_blocks(text: &str) -> Vec<ChatBlock> {
    let mut blocks = Vec::new();
    let mut buf: Vec<&str> = Vec::new();
    let (mut code, mut lang) = (false, None::<String>);
    let flush = |blocks: &mut Vec<ChatBlock>, buf: &mut Vec<&str>, code: bool, lang: &Option<String>| {
        let joined = buf.join("\n");
        if code {
            blocks.push(ChatBlock { code: true, text: joined, language: lang.clone() });
        } else {
            let prose = joined.trim_matches(['\n', ' ', '\t']);
            if !prose.is_empty() {
                blocks.push(ChatBlock { code: false, text: prose.into(), language: None });
            }
        }
        buf.clear();
    };
    let text = text.replace("\r\n", "\n");
    for raw in text.split('\n') {
        if let Some(rest) = raw.trim_start().strip_prefix("```") {
            flush(&mut blocks, &mut buf, code, &lang);
            lang = if code { None } else { Some(rest.trim().to_string()).filter(|l| !l.is_empty()) };
            code = !code;
            continue;
        }
        buf.push(raw);
    }
    if code || !buf.is_empty() {
        flush(&mut blocks, &mut buf, code, &lang);
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::ChatEvent::*;
    use super::*;

    fn texts(s: &ChatSession) -> Vec<&str> {
        s.messages().iter().map(|m| m.text.as_str()).collect()
    }

    #[test]
    fn first_question_starts_a_new_conversation_and_the_next_one_resumes_it() {
        let mut s = ChatSession::default();
        assert_eq!(s.begin("привет"), None);
        assert!(s.busy);
        s.apply(SessionStarted("S1".into()));
        s.apply(TextDelta("При".into()));
        s.apply(TextDelta("вет".into()));
        s.apply(Completed(Some("Привет".into())));
        assert!(!s.busy);
        assert_eq!(s.begin("а ещё?").as_deref(), Some("S1"));
        assert_eq!(texts(&s), ["привет", "Привет", "а ещё?", ""]);
        assert_eq!(s.messages().iter().map(|m| m.from_user).collect::<Vec<_>>(), [true, false, true, false]);
    }

    #[test]
    fn new_chat_forgets_the_session_and_the_transcript() {
        let mut s = ChatSession::default();
        s.begin("q");
        s.apply(SessionStarted("S1".into()));
        s.apply(Completed(Some("a".into())));
        assert_eq!(s.session_id.as_deref(), Some("S1"));
        assert_eq!(s.messages().len(), 2);
        s.reset();
        assert_eq!(s.session_id, None);
        assert!(s.messages().is_empty());
        assert_eq!(s.begin("снова"), None);
    }

    #[test]
    fn whole_message_after_deltas_does_not_duplicate_text() {
        let mut s = ChatSession::default();
        s.begin("q");
        s.apply(TextDelta("Да".into()));
        s.apply(TextReplace("Да".into()));
        s.apply(TextDelta("!".into()));
        s.apply(Completed(Some("Да!".into())));
        assert_eq!(texts(&s)[1], "Да!");
    }

    #[test]
    fn whole_messages_replace_the_answer_when_the_cli_sends_no_deltas() {
        let mut s = ChatSession::default();
        s.begin("q");
        s.apply(TextReplace("черновик".into()));
        s.apply(TextReplace("ответ".into()));
        s.apply(Completed(None));
        assert_eq!(texts(&s)[1], "ответ");
    }

    #[test]
    fn final_text_fills_an_answer_that_never_streamed() {
        let mut s = ChatSession::default();
        s.begin("q");
        s.apply(Completed(Some("итог".into())));
        assert_eq!(texts(&s)[1], "итог");
    }

    #[test]
    fn failure_before_any_text_drops_the_turn_and_hands_the_question_back() {
        let mut s = ChatSession::default();
        s.begin("мой вопрос");
        assert_eq!(s.apply(Failed("Claude Code не установлен".into())).as_deref(), Some("мой вопрос"));
        assert!(s.messages().is_empty());
        assert!(!s.busy);
        assert_eq!(s.error.as_deref(), Some("Claude Code не установлен"));
    }

    #[test]
    fn failure_after_some_text_keeps_it_and_shows_the_error() {
        let mut s = ChatSession::default();
        s.begin("q");
        s.apply(TextDelta("начало".into()));
        assert_eq!(s.apply(Failed("Нет ответа 5 минут".into())), None);
        assert_eq!(texts(&s)[1], "начало");
        assert_eq!(s.error.as_deref(), Some("Нет ответа 5 минут"));
        assert_eq!(s.begin("ещё"), None, "no session id was ever reported");
        assert_eq!(s.error, None, "a new question clears the old error");
    }

    #[test]
    fn stop_keeps_what_was_printed() {
        let mut s = ChatSession::default();
        s.begin("q");
        s.apply(TextDelta("уже напечатано".into()));
        assert_eq!(s.stop(), None);
        assert!(!s.busy);
        assert_eq!(texts(&s)[1], "уже напечатано");
    }

    #[test]
    fn stop_before_any_text_hands_the_question_back() {
        let mut s = ChatSession::default();
        s.begin("вопрос");
        assert_eq!(s.stop().as_deref(), Some("вопрос"));
        assert!(s.messages().is_empty());
    }

    fn block(code: bool, text: &str, language: Option<&str>) -> ChatBlock {
        ChatBlock { code, text: text.into(), language: language.map(Into::into) }
    }

    #[test]
    fn plain_text_is_one_block() {
        assert_eq!(split_blocks("Просто текст.\r\nВторая строка.\n"), [block(false, "Просто текст.\nВторая строка.", None)]);
    }

    #[test]
    fn fenced_code_becomes_a_separate_block_with_its_language() {
        let text = "Вот так:\n\n```csharp\nvar s = \"abc\";\n  Console.WriteLine(s);\n```\nГотово.";
        assert_eq!(
            split_blocks(text),
            [block(false, "Вот так:", None), block(true, "var s = \"abc\";\n  Console.WriteLine(s);", Some("csharp")), block(false, "Готово.", None)]
        );
    }

    #[test]
    fn unclosed_fence_while_streaming_is_code_to_the_end() {
        assert_eq!(split_blocks("Код:\n```\ndir /b"), [block(false, "Код:", None), block(true, "dir /b", None)]);
    }

    #[test]
    fn empty_text_has_no_blocks() {
        assert!(split_blocks("").is_empty());
    }
}
