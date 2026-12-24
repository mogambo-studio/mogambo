//! A conversation with an assistant that builds in the document (record
//! 0018).
//!
//! This is the part that knows the service's request format and nothing
//! of the operating system: it writes each request's body and reads each
//! reply, and the shell carries them over HTTPS with the person's key,
//! which never comes here. The assistant has one tool, to replace the
//! document's text and build it; it is answered with the build's report
//! and a picture, as a person at the editor would see.
//!
//! The format is the Messages API's, as published: a request of `model`,
//! `max_tokens`, `system`, `tools` and `messages`; a reply whose `content`
//! is kept whole and sent back, and whose `stop_reason` says whether tools
//! are to be run.

use mogambo_json::{Value, parse};

/// Where requests go, and the headers beside the key's.
pub const URL: &str = "https://api.anthropic.com/v1/messages";
/// The header that carries the key.
pub const KEY_HEADER: &str = "x-api-key";
/// The other headers every request needs.
pub const HEADERS: &[(&str, &str)] = &[
    ("content-type", "application/json"),
    ("anthropic-version", "2026-10-21"),
];

/// The name the person's key is kept under in the system's keeper.
#[cfg(any(windows, target_os = "linux"))]
pub const ACCOUNT: &str = "assistant-key";

/// What the service answered: a status and a body, or why none came.
#[cfg(any(windows, target_os = "linux"))]
pub type Reply = Result<(u16, String), String>;

/// What a system gives the assistant: a keeper for a key under a name, and
/// a way to send to the service. Each is the system's own.
#[cfg(any(windows, target_os = "linux"))]
pub struct System {
    /// The key kept under a name, if one is.
    pub key: fn(&str) -> Result<Option<String>, String>,
    /// Keeps a key under a name.
    pub keep: fn(&str, &str) -> Result<(), String>,
    /// Forgets the key under a name; no error if none is kept.
    pub forget: fn(&str) -> Result<(), String>,
    /// Sends a body to an address with a key, and waits for the status
    /// and the reply.
    pub request: fn(&str, &str, &str) -> Reply,
}

/// Tries a system's keeper and its sending against a stand-in for the
/// service on this machine: keeps a key that is no secret under a name of
/// the test's own, reads it back, sends it as a request would, and
/// forgets it. The person's key is never touched or sent.
#[cfg(any(windows, target_os = "linux"))]
pub fn self_test(system: &System, url: &str) -> Result<(), String> {
    const NAME: &str = "assistant-self-test";
    const KEY: &str = "mogambo-self-test-key-not-a-secret";
    if !(url.starts_with("https://localhost:") || url.starts_with("https://127.0.0.1:")) {
        return Err(String::from(
            "the self-test sends only to https://localhost or https://127.0.0.1, with a port",
        ));
    }
    (system.forget)(NAME).map_err(|e| format!("forgetting an old test key: {e}"))?;
    (system.keep)(NAME, KEY).map_err(|e| format!("keeping the test key: {e}"))?;
    let sent = match (system.key)(NAME) {
        Ok(Some(k)) if k == KEY => (system.request)(url, &k, r#"{"self_test":true}"#)
            .map_err(|e| format!("sending: {e}"))
            .and_then(|(status, body)| {
                if status == 200 {
                    Ok(())
                } else {
                    Err(format!("the stand-in answered {status}: {body}"))
                }
            }),
        Ok(Some(_)) => Err(String::from("the key read back is not the key kept")),
        Ok(None) => Err(String::from("the key kept was not found again")),
        Err(e) => Err(format!("reading the test key: {e}")),
    };
    // Forgotten whatever happened, and seen to be gone.
    let forgotten = (system.forget)(NAME).map_err(|e| format!("forgetting the test key: {e}"));
    sent?;
    forgotten?;
    match (system.key)(NAME) {
        Ok(None) => Ok(()),
        Ok(Some(_)) => Err(String::from(
            "the test key is still kept after forgetting it",
        )),
        Err(e) => Err(format!("reading after forgetting: {e}")),
    }
}

/// The model used unless the person chooses another.
pub const DEFAULT_MODEL: &str = "claude-opus-5-6";

/// Tool calls in one turn before the conversation stops to ask the person,
/// so a build that keeps failing cannot run up a bill unseen.
const MOST_BUILDS: usize = 12;

const TOOL: &str = "build_document";

const INSTRUCTIONS: &str = "You are the assistant in Mogambo, a parametric CAD application. \
The model is a text document: parameters, sketches, features and expectations. The person sees \
that text in an editor beside a 3D view, and can edit it themselves.\n\n\
To make or change a part, call build_document with the whole new text of the document. It \
replaces the document, builds it, and answers with the build's report and a picture of the \
result. If the build fails, the report says where and why: fix the text and build again. Keep \
what the person already has unless they ask you to change it, keep their names and comments, \
and prefer parameters with units for sizes they may want to change. Add an `expect` line when a \
volume or count is known, so mistakes show.\n\n\
Look at the picture before you answer: if it is not what was asked for, fix it. When you are \
done, say briefly what you made or changed, with the sizes that matter. If the request is \
unclear in a way that changes the part, ask before building. Everything about the format \
follows.\n\n";

/// The format's specification and an example, which the assistant works
/// from.
const FORMAT: &str = concat!(
    include_str!("../../../docs/format/document.md"),
    "\n## Example\n\n```\n",
    include_str!("../../../docs/format/examples/bracket.mogprt"),
    "```\n"
);

/// What a build the assistant asked for gave.
pub struct Built {
    /// The build's report, as JSON text.
    pub report: String,
    /// A PNG of the result, if there is a body to draw.
    pub picture: Option<Vec<u8>>,
    /// True if the document did not build or an expectation was not met.
    pub failed: bool,
}

/// What to do after a reply.
#[derive(Debug, PartialEq)]
pub enum Next {
    /// Send this body, and bring the reply back.
    Request(String),
    /// The turn is over: show the person this.
    Say(String),
    /// The turn failed: tell the person why. The conversation stands as it
    /// was before the turn.
    Failed(String),
}

/// A conversation.
pub struct Chat {
    model: String,
    messages: Vec<Value>,
    /// How many messages there were before the turn in hand.
    turn_start: usize,
    builds: usize,
}

fn object(pairs: Vec<(&str, Value)>) -> Value {
    Value::object(pairs)
}

fn text_block(text: &str) -> Value {
    object(vec![
        ("type", Value::from("text")),
        ("text", Value::from(text)),
    ])
}

/// Base64 (RFC 4648), as the service takes pictures.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (k, &b)| n | (u32::from(b) << (16 - 8 * k)));
        for k in 0..4 {
            if k <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

impl Chat {
    /// An empty conversation with `model`.
    pub fn new(model: &str) -> Self {
        Self {
            model: model.to_owned(),
            messages: Vec::new(),
            turn_start: 0,
            builds: 0,
        }
    }

    /// True if nothing has been said yet.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// Begins a turn: what the person wrote, with the document as it stands.
    /// Returns the request's body.
    pub fn say(&mut self, text: &str, document: &str) -> String {
        self.turn_start = self.messages.len();
        self.builds = 0;
        let content =
            format!("The document as it stands:\n\n<document>\n{document}\n</document>\n\n{text}");
        self.messages.push(object(vec![
            ("role", Value::from("user")),
            ("content", Value::from(content)),
        ]));
        self.body()
    }

    fn body(&self) -> String {
        let tool = object(vec![
            ("name", Value::from(TOOL)),
            (
                "description",
                Value::from(
                    "Replaces the document with `source`, builds it, and returns the build's \
                     report and a picture of the result.",
                ),
            ),
            (
                "input_schema",
                parse(
                    r#"{"type":"object","properties":{"source":{"type":"string","description":"The whole text of the document."}},"required":["source"],"additionalProperties":false}"#,
                )
                .expect("the schema is valid JSON"),
            ),
        ]);
        // The instructions and the format never change, so they are cached;
        // the document, which does, travels in the messages.
        let system = object(vec![
            ("type", Value::from("text")),
            ("text", Value::from(format!("{INSTRUCTIONS}{FORMAT}"))),
            (
                "cache_control",
                object(vec![("type", Value::from("ephemeral"))]),
            ),
        ]);
        object(vec![
            ("model", Value::from(self.model.as_str())),
            ("max_tokens", Value::from(16000)),
            (
                "output_config",
                object(vec![("effort", Value::from("high"))]),
            ),
            ("system", Value::Array(vec![system])),
            ("tools", Value::Array(vec![tool])),
            ("messages", Value::Array(self.messages.clone())),
        ])
        .to_compact()
    }

    /// Forgets the turn in hand, as if it had not been asked.
    fn abandon(&mut self) {
        self.messages.truncate(self.turn_start);
    }

    /// Takes the reply to the last request: its HTTP status and body, or
    /// why none came. `build` replaces the document and builds it when the
    /// assistant asks.
    pub fn hear(
        &mut self,
        reply: Result<(u16, &str), &str>,
        build: &mut dyn FnMut(&str) -> Built,
    ) -> Next {
        let (status, body) = match reply {
            Ok(r) => r,
            Err(why) => {
                self.abandon();
                return Next::Failed(format!("The assistant could not be reached: {why}"));
            }
        };
        let parsed = parse(body).ok();
        if status != 200 {
            self.abandon();
            let said = parsed
                .as_ref()
                .and_then(|v| v.get("error"))
                .and_then(|e| e.get("message"))
                .and_then(Value::as_str)
                .unwrap_or("no reason was given");
            return Next::Failed(match status {
                401 => String::from("The service refused the key. Set it again from the panel."),
                429 => format!("The service is busy or the key's limit is reached: {said}"),
                _ => format!("The service answered with an error ({status}): {said}"),
            });
        }
        let Some(message) = parsed else {
            self.abandon();
            return Next::Failed(String::from("The service's reply could not be read."));
        };
        let content = message
            .get("content")
            .and_then(Value::as_array)
            .map(<[Value]>::to_vec)
            .unwrap_or_default();
        let stop = message
            .get("stop_reason")
            .and_then(Value::as_str)
            .unwrap_or("");
        let said: Vec<&str> = content
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect();
        let said = said.join("\n\n");
        match stop {
            "tool_use" => {}
            "refusal" => {
                self.abandon();
                return Next::Failed(String::from("The assistant declined this request."));
            }
            "max_tokens" => {
                self.abandon();
                return Next::Failed(String::from(
                    "The assistant's answer was cut off for length. Ask for less at once.",
                ));
            }
            _ => {
                // The turn is over. The reply is kept whole, so the next
                // turn follows from it.
                self.messages.push(object(vec![
                    ("role", Value::from("assistant")),
                    ("content", Value::Array(content.clone())),
                ]));
                return Next::Say(if said.is_empty() {
                    String::from("Done.")
                } else {
                    said
                });
            }
        }
        // Tools are run only when the reply stopped to have them run.
        let mut results = Vec::new();
        for block in &content {
            if block.get("type").and_then(Value::as_str) != Some("tool_use") {
                continue;
            }
            let id = block.get("id").and_then(Value::as_str).unwrap_or("");
            let source = block
                .get("input")
                .and_then(|i| i.get("source"))
                .and_then(Value::as_str);
            let named = block.get("name").and_then(Value::as_str) == Some(TOOL);
            let (blocks, failed) = match (named, source) {
                (true, Some(source)) => {
                    self.builds += 1;
                    let built = build(source);
                    let mut blocks = vec![text_block(&built.report)];
                    if let Some(png) = &built.picture {
                        blocks.push(object(vec![
                            ("type", Value::from("image")),
                            (
                                "source",
                                object(vec![
                                    ("type", Value::from("base64")),
                                    ("media_type", Value::from("image/png")),
                                    ("data", Value::from(base64(png))),
                                ]),
                            ),
                        ]));
                    }
                    (blocks, built.failed)
                }
                _ => (
                    vec![text_block(
                        "build_document takes `source`, the whole text of the document.",
                    )],
                    true,
                ),
            };
            results.push(object(vec![
                ("type", Value::from("tool_result")),
                ("tool_use_id", Value::from(id)),
                ("content", Value::Array(blocks)),
                ("is_error", Value::from(failed)),
            ]));
        }
        self.messages.push(object(vec![
            ("role", Value::from("assistant")),
            ("content", Value::Array(content)),
        ]));
        self.messages.push(object(vec![
            ("role", Value::from("user")),
            ("content", Value::Array(results)),
        ]));
        if self.builds >= MOST_BUILDS {
            // The document keeps the last build; the conversation keeps
            // what was done, so the person can say to go on.
            return Next::Say(format!(
                "{said}\n\nI have built {MOST_BUILDS} times this turn and stopped to check with \
                 you. Say to go on if you want me to keep trying."
            )
            .trim()
            .to_owned());
        }
        Next::Request(self.body())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(report: &str, failed: bool) -> Built {
        Built {
            report: report.to_owned(),
            picture: Some(vec![0x89, b'P', b'N', b'G']),
            failed,
        }
    }

    #[test]
    fn a_turn_builds_then_answers() {
        let mut chat = Chat::new(DEFAULT_MODEL);
        let body = parse(&chat.say("Make a 10 mm cube.", "mogambo 0\n")).unwrap();
        assert_eq!(
            body.get("model").and_then(Value::as_str),
            Some(DEFAULT_MODEL)
        );
        let first = &body.get("messages").unwrap().as_array().unwrap()[0];
        let asked = first.get("content").and_then(Value::as_str).unwrap();
        assert!(asked.contains("<document>\nmogambo 0\n") && asked.ends_with("Make a 10 mm cube."));
        // The format is in the cached system text; no key is anywhere.
        let system = &body.get("system").unwrap().as_array().unwrap()[0];
        assert!(
            system
                .get("text")
                .and_then(Value::as_str)
                .unwrap()
                .contains("expect volume")
        );
        assert!(system.get("cache_control").is_some());

        // The assistant asks for a build.
        let reply = r#"{"content":[{"type":"thinking","thinking":"","signature":"s"},{"type":"text","text":"Building."},{"type":"tool_use","id":"toolu_1","name":"build_document","input":{"source":"cube text"}}],"stop_reason":"tool_use"}"#;
        let mut sources = Vec::new();
        let next = chat.hear(Ok((200, reply)), &mut |s| {
            sources.push(s.to_owned());
            built("{\"ok\":true}", false)
        });
        assert_eq!(sources, vec!["cube text"]);
        let Next::Request(body) = next else {
            panic!("{next:?}")
        };
        let body = parse(&body).unwrap();
        let messages = body.get("messages").unwrap().as_array().unwrap();
        assert_eq!(messages.len(), 3);
        // Its reply went back whole, thinking and all, and the result
        // answers the call by its id, with the report and the picture.
        let echoed = messages[1].get("content").unwrap().as_array().unwrap();
        assert_eq!(echoed.len(), 3);
        let result = &messages[2].get("content").unwrap().as_array().unwrap()[0];
        assert_eq!(
            result.get("tool_use_id").and_then(Value::as_str),
            Some("toolu_1")
        );
        assert_eq!(result.get("is_error"), Some(&Value::from(false)));
        let blocks = result.get("content").unwrap().as_array().unwrap();
        assert_eq!(blocks[1].get("type").and_then(Value::as_str), Some("image"));
        let data = blocks[1]
            .get("source")
            .unwrap()
            .get("data")
            .and_then(Value::as_str);
        assert_eq!(data, Some("iVBORw=="));

        // Then it answers, and the turn ends.
        let reply =
            r#"{"content":[{"type":"text","text":"A 10 mm cube."}],"stop_reason":"end_turn"}"#;
        let next = chat.hear(Ok((200, reply)), &mut |_| unreachable!());
        assert_eq!(next, Next::Say(String::from("A 10 mm cube.")));
    }

    #[test]
    fn failures_leave_the_conversation_as_it_was() {
        let mut chat = Chat::new(DEFAULT_MODEL);
        chat.say("Hello", "");
        let next = chat.hear(
            Ok((
                401,
                r#"{"error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
            )),
            &mut |_| unreachable!(),
        );
        assert!(
            matches!(&next, Next::Failed(m) if m.contains("refused the key")),
            "{next:?}"
        );
        assert!(chat.is_empty());
        chat.say("Hello", "");
        let next = chat.hear(Err("no network"), &mut |_| unreachable!());
        assert!(matches!(&next, Next::Failed(m) if m.contains("no network")));
        assert!(chat.is_empty());
        chat.say("Hello", "");
        let refused = r#"{"content":[],"stop_reason":"refusal"}"#;
        assert!(matches!(
            chat.hear(Ok((200, refused)), &mut |_| unreachable!()),
            Next::Failed(_)
        ));
        assert!(chat.is_empty());
    }

    #[test]
    fn a_turn_that_keeps_building_stops_to_ask() {
        let mut chat = Chat::new(DEFAULT_MODEL);
        chat.say("Try", "");
        let reply = r#"{"content":[{"type":"tool_use","id":"t","name":"build_document","input":{"source":"x"}}],"stop_reason":"tool_use"}"#;
        let mut count = 0;
        loop {
            let next = chat.hear(Ok((200, reply)), &mut |_| {
                count += 1;
                built("{\"error\":\"no\"}", true)
            });
            match next {
                Next::Request(_) => {}
                Next::Say(text) => {
                    assert!(text.contains("stopped to check"), "{text}");
                    break;
                }
                Next::Failed(why) => panic!("{why}"),
            }
        }
        assert_eq!(count, MOST_BUILDS);
        // A tool call without its source is answered as an error, not run.
        let mut chat = Chat::new(DEFAULT_MODEL);
        chat.say("Try", "");
        let bad = r#"{"content":[{"type":"tool_use","id":"t","name":"build_document","input":{}}],"stop_reason":"tool_use"}"#;
        let Next::Request(body) = chat.hear(Ok((200, bad)), &mut |_| unreachable!()) else {
            panic!()
        };
        assert!(body.contains("\"is_error\":true"));
    }
}
