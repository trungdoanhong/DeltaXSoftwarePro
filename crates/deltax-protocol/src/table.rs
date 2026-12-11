//! The per-profile command table (how each command completes, what class it is, what it
//! answers) and the classification of received lines that every family shares.

use crate::line::{canonical_head, Parsed};
use crate::profile::{
    ClassDef, CommandDef, CompletionDef, RoleDef, TimeoutDef, UnsolicitedDef, WireDef,
};
use deltax_contract::{CommandClass, Completion, LineClass, ReferenceCategory, ReferenceItem};
use regex::Regex;

/// A family's vocabulary of state effects, named in the profile's `effect` fields.
pub(crate) trait Effect: Copy + Send + Sync + 'static {
    fn from_name(name: &str) -> Option<Self>;
}

/// For families whose received lines carry no state: no effect name is valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoEffect {}

impl Effect for NoEffect {
    fn from_name(_name: &str) -> Option<Self> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TimeoutKind {
    /// `safety.command_timeout_ms`.
    Command,
    /// Estimated from distance and speed, capped by `safety.motion_timeout_ms`.
    Motion,
    /// `safety.motion_timeout_ms` (homing and moves of unknown length).
    Long,
    /// The `P` word in milliseconds plus the command timeout.
    Dwell,
    Fixed(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MotionField {
    Feed,
    Accel,
    Jerk,
    Start,
    End,
    StartEnd,
}

/// A reply pattern; `{n}` in the profile text stands for the command's first number.
#[derive(Clone, Debug)]
pub(crate) enum Pattern {
    Fixed(Regex),
    Template(String),
}

impl Pattern {
    fn compile(text: &str) -> Result<Self, String> {
        if text.contains("{n}") {
            // Check the template with a sample number so a bad one fails at load time.
            Regex::new(&text.replace("{n}", "0")).map_err(|e| e.to_string())?;
            Ok(Pattern::Template(text.to_string()))
        } else {
            Regex::new(text)
                .map(Pattern::Fixed)
                .map_err(|e| e.to_string())
        }
    }

    fn is_match(&self, command: &Parsed, line: &str) -> bool {
        match self {
            Pattern::Fixed(regex) => regex.is_match(line),
            Pattern::Template(template) => {
                let Some(number) = command.first_number() else {
                    return false;
                };
                let text = template.replace("{n}", &format!("{}", number.round() as i64));
                Regex::new(&text).map(|r| r.is_match(line)).unwrap_or(false)
            }
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct CommandEntry<E> {
    /// Canonical names; one ending in `:` matches any `Key:value` line with that key.
    pub heads: Vec<String>,
    pub rest: Option<Regex>,
    pub class: CommandClass,
    pub completion: Completion,
    pub timeout: TimeoutKind,
    pub reply: Option<Pattern>,
    pub reply_end: Option<Pattern>,
    pub effect: Option<E>,
    pub params: Vec<(char, MotionField)>,
    /// Refused unless the operator (or the app itself) sends it.
    pub operator_only: bool,
    /// Answered at once, also while the robot's software stop is latched.
    pub while_stopped: bool,
}

/// How a received line relates to the answer the command in flight expects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReplyMatch {
    No,
    /// Part of the answer; more lines follow.
    Part,
    /// The line that ends the answer.
    Last,
}

impl<E: Effect> CommandEntry<E> {
    /// Match `line` against this command's reply patterns.
    pub fn match_reply(&self, command: &Parsed, line: &str) -> ReplyMatch {
        match (&self.reply, &self.reply_end) {
            (None, None) => ReplyMatch::No,
            (Some(reply), None) => {
                if reply.is_match(command, line) {
                    ReplyMatch::Last
                } else {
                    ReplyMatch::No
                }
            }
            (reply, Some(end)) => {
                if end.is_match(command, line) {
                    ReplyMatch::Last
                } else if reply.as_ref().is_none_or(|r| r.is_match(command, line)) {
                    ReplyMatch::Part
                } else {
                    ReplyMatch::No
                }
            }
        }
    }

    /// The command names no reply pattern: any line answers it.
    pub fn any_reply(&self) -> bool {
        self.reply.is_none() && self.reply_end.is_none()
    }
}

pub(crate) struct CommandTable<E> {
    entries: Vec<CommandEntry<E>>,
    reference: Vec<ReferenceItem>,
}

impl<E: Effect> CommandTable<E> {
    pub fn build(profile_id: &str, defs: &[CommandDef]) -> Result<Self, String> {
        let mut entries = Vec::with_capacity(defs.len());
        let mut reference = Vec::new();
        for def in defs {
            let context = |what: &str| format!("command `{}`: {what}", def.name);
            let mut heads = vec![canonical_head(&def.name)];
            for alias in &def.aliases {
                let head = canonical_head(alias);
                if !heads.contains(&head) {
                    heads.push(head);
                }
            }
            let rest = match &def.rest {
                Some(text) => Some(Regex::new(text).map_err(|e| context(&e.to_string()))?),
                None => None,
            };
            let reply = match &def.reply {
                Some(text) => Some(Pattern::compile(text).map_err(|e| context(&e))?),
                None => None,
            };
            let reply_end = match &def.reply_end {
                Some(text) => Some(Pattern::compile(text).map_err(|e| context(&e))?),
                None => None,
            };
            let effect = match &def.effect {
                Some(name) => Some(
                    E::from_name(name)
                        .ok_or_else(|| context(&format!("unknown effect `{name}`")))?,
                ),
                None => None,
            };
            let timeout = match &def.timeout {
                TimeoutDef::Ms(ms) => TimeoutKind::Fixed(*ms),
                TimeoutDef::Kind(kind) => match kind.as_str() {
                    "command" => TimeoutKind::Command,
                    "motion" => TimeoutKind::Motion,
                    "long" => TimeoutKind::Long,
                    "dwell" => TimeoutKind::Dwell,
                    other => return Err(context(&format!("unknown timeout `{other}`"))),
                },
            };
            // A move that may go unanswered would leave the app guessing where the machine is.
            if def.completion == CompletionDef::Optional && def.class == ClassDef::Motion {
                return Err(context("a motion command cannot have an optional reply"));
            }
            let mut params = Vec::new();
            for (letter, field) in &def.params {
                let mut chars = letter.chars();
                let (Some(letter), None) = (chars.next(), chars.next()) else {
                    return Err(context("a params key must be one letter"));
                };
                let field = match field.as_str() {
                    "feed" => MotionField::Feed,
                    "accel" => MotionField::Accel,
                    "jerk" => MotionField::Jerk,
                    "start" => MotionField::Start,
                    "end" => MotionField::End,
                    "start_end" => MotionField::StartEnd,
                    other => return Err(context(&format!("unknown motion field `{other}`"))),
                };
                params.push((letter.to_ascii_uppercase(), field));
            }
            if def.confirm.is_some() && !def.operator_only {
                return Err(context(
                    "a line the operator confirms must be operator_only",
                ));
            }
            if let Some(summary) = &def.summary {
                let name = def.title.clone().unwrap_or_else(|| def.name.clone());
                reference.push(ReferenceItem {
                    summary_vi: None,
                    signature: def.signature.clone().unwrap_or_else(|| name.clone()),
                    name,
                    category: ReferenceCategory::DeviceCommand,
                    summary: summary.clone(),
                    example: def.example.clone(),
                    profile: Some(profile_id.to_string()),
                });
            }
            entries.push(CommandEntry {
                heads,
                rest,
                class: match def.class {
                    ClassDef::Query => CommandClass::Query,
                    ClassDef::Change => CommandClass::Change,
                    ClassDef::Motion => CommandClass::Motion,
                },
                completion: match def.completion {
                    CompletionDef::Ack => Completion::Ack,
                    CompletionDef::Reply => Completion::Reply,
                    CompletionDef::Immediate => Completion::Immediate,
                    CompletionDef::Optional => Completion::Optional,
                },
                timeout,
                reply,
                reply_end,
                effect,
                params,
                operator_only: def.operator_only,
                while_stopped: def.while_stopped,
            });
        }
        Ok(Self { entries, reference })
    }

    /// The first entry matching the command, in file order (specific forms come first).
    pub fn lookup(&self, command: &Parsed) -> Option<&CommandEntry<E>> {
        self.entries.iter().find(|entry| {
            let named = entry.heads.iter().any(|head| {
                head == &command.head || command.key.as_deref().is_some_and(|key| head == key)
            });
            named
                && entry
                    .rest
                    .as_ref()
                    .is_none_or(|rest| rest.is_match(&command.rest))
        })
    }

    pub fn reference(&self) -> &[ReferenceItem] {
        &self.reference
    }
}

/// A known line the device sends on its own.
pub(crate) struct Note<N> {
    pub pattern: Regex,
    pub role: RoleDef,
    pub effect: Option<N>,
}

pub(crate) fn build_notes<N: Effect>(defs: &[UnsolicitedDef]) -> Result<Vec<Note<N>>, String> {
    defs.iter()
        .map(|def| {
            let pattern = Regex::new(&def.pattern)
                .map_err(|e| format!("unsolicited `{}`: {e}", def.pattern))?;
            let effect = match &def.effect {
                Some(name) => Some(N::from_name(name).ok_or_else(|| {
                    format!("unsolicited `{}`: unknown effect `{name}`", def.pattern)
                })?),
                None => None,
            };
            Ok(Note {
                pattern,
                role: def.role,
                effect,
            })
        })
        .collect()
}

pub(crate) fn find_note<'a, N>(notes: &'a [Note<N>], line: &str) -> Option<&'a Note<N>> {
    notes.iter().find(|note| note.pattern.is_match(line))
}

/// Acknowledgement and error texts of a profile.
#[derive(Clone, Debug)]
pub(crate) struct Wire {
    pub ack: String,
    pub error_prefixes: Vec<String>,
    pub max_line_len: usize,
}

impl Wire {
    pub fn new(def: &WireDef) -> Self {
        Self {
            ack: def.ack.trim().to_string(),
            error_prefixes: def.error_prefixes.clone(),
            max_line_len: def.max_line_len,
        }
    }

    pub fn is_ack(&self, line: &str) -> bool {
        !self.ack.is_empty() && line.trim().eq_ignore_ascii_case(&self.ack)
    }

    pub fn is_error(&self, line: &str) -> bool {
        let line = line.trim();
        self.error_prefixes.iter().any(|prefix| {
            line.len() >= prefix.len()
                && line.is_char_boundary(prefix.len())
                && line[..prefix.len()].eq_ignore_ascii_case(prefix)
        })
    }
}

/// What is known about the command awaiting completion when a line arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InFlight {
    /// Nothing is waiting.
    None,
    /// A command the profile does not list: it completes on the acknowledgement.
    Unlisted,
    Listed {
        completion: Completion,
        reply: ReplyMatch,
    },
}

/// Decide how a received line relates to the command in flight.
///
/// The order matters: an error line always fails the command; the answer the command expects
/// is recognised before the same text is taken for an automatic report; a known unsolicited
/// line never completes anything.
pub(crate) fn classify(
    wire: &Wire,
    in_flight: InFlight,
    note: Option<RoleDef>,
    line: &str,
) -> LineClass {
    let text = line.trim();
    if text.is_empty() {
        return LineClass::Unsolicited;
    }
    let error = || LineClass::Error {
        message: text.to_string(),
    };
    let noted = |role: RoleDef, acknowledged: bool| match role {
        RoleDef::Report => LineClass::Unsolicited,
        RoleDef::Data => LineClass::Data { done: false },
        RoleDef::Reject if acknowledged => error(),
        RoleDef::Reject => LineClass::Unsolicited,
    };
    match in_flight {
        InFlight::None => LineClass::Unsolicited,
        InFlight::Listed {
            completion: Completion::Immediate,
            ..
        } => LineClass::Unsolicited,
        InFlight::Unlisted => {
            if wire.is_error(text) {
                error()
            } else if wire.is_ack(text) {
                LineClass::Ack
            } else if let Some(role) = note {
                noted(role, true)
            } else {
                LineClass::Data { done: false }
            }
        }
        InFlight::Listed {
            completion: Completion::Ack,
            reply,
        } => {
            if wire.is_error(text) {
                error()
            } else if wire.is_ack(text) {
                LineClass::Ack
            } else if reply != ReplyMatch::No {
                LineClass::Data { done: false }
            } else if let Some(role) = note {
                noted(role, true)
            } else {
                LineClass::Data { done: false }
            }
        }
        InFlight::Listed {
            completion: Completion::Reply | Completion::Optional,
            reply,
        } => {
            if wire.is_error(text) {
                error()
            } else {
                match reply {
                    ReplyMatch::Last => LineClass::Data { done: true },
                    ReplyMatch::Part => LineClass::Data { done: false },
                    ReplyMatch::No if wire.is_ack(text) => LineClass::Ack,
                    ReplyMatch::No => match note {
                        Some(role) => noted(role, false),
                        None => LineClass::Data { done: false },
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire() -> Wire {
        Wire::new(&WireDef::default())
    }

    #[test]
    fn ack_and_error_texts() {
        let w = wire();
        for line in ["Ok", "ok", " OK \r", "oK"] {
            assert!(w.is_ack(line), "{line}");
        }
        for line in ["Okay", "Ok!", "", "YesDelta"] {
            assert!(!w.is_ack(line), "{line}");
        }
        for line in [
            "Unknown:Gcode!",
            "Error:XYZ position is unknown; home with G28",
            "unknown:x",
            "ERROR: y",
        ] {
            assert!(w.is_error(line), "{line}");
        }
        for line in ["Ok", "Unknown", "An Error: no", ""] {
            assert!(!w.is_error(line), "{line}");
        }
    }

    #[test]
    fn classification_table() {
        let w = wire();
        let ack = |reply| InFlight::Listed {
            completion: Completion::Ack,
            reply,
        };
        let reply = |reply| InFlight::Listed {
            completion: Completion::Reply,
            reply,
        };
        let data = |done| LineClass::Data { done };
        let error = |text: &str| LineClass::Error {
            message: text.to_string(),
        };
        let cases: Vec<(InFlight, Option<RoleDef>, &str, LineClass)> = vec![
            // Nothing in flight: nothing can be completed or failed.
            (InFlight::None, None, "Ok", LineClass::Unsolicited),
            (
                InFlight::None,
                None,
                "Unknown:Gcode!",
                LineClass::Unsolicited,
            ),
            (
                InFlight::None,
                Some(RoleDef::Reject),
                "Delta:Stop",
                LineClass::Unsolicited,
            ),
            // Acknowledged commands.
            (ack(ReplyMatch::No), None, "Ok", LineClass::Ack),
            (
                ack(ReplyMatch::No),
                None,
                "Unknown:Gcode!",
                error("Unknown:Gcode!"),
            ),
            (
                ack(ReplyMatch::No),
                Some(RoleDef::Report),
                "I0 V1",
                LineClass::Unsolicited,
            ),
            (
                ack(ReplyMatch::No),
                Some(RoleDef::Data),
                "Replace F1",
                data(false),
            ),
            (
                ack(ReplyMatch::No),
                Some(RoleDef::Reject),
                "Delta:Stop",
                error("Delta:Stop"),
            ),
            (ack(ReplyMatch::No), None, "something else", data(false)),
            (
                ack(ReplyMatch::Last),
                Some(RoleDef::Report),
                "P0:1.00",
                data(false),
            ),
            // Commands answered by data.
            (reply(ReplyMatch::Last), None, "1,2,3", data(true)),
            (
                reply(ReplyMatch::Part),
                None,
                "@Delta X Robotics",
                data(false),
            ),
            (
                reply(ReplyMatch::Last),
                Some(RoleDef::Report),
                "P0:5.32",
                data(true),
            ),
            (
                reply(ReplyMatch::No),
                Some(RoleDef::Report),
                "I0 V1",
                LineClass::Unsolicited,
            ),
            (
                reply(ReplyMatch::No),
                Some(RoleDef::Reject),
                "Delta:Stop",
                LineClass::Unsolicited,
            ),
            (reply(ReplyMatch::No), None, "Ok", LineClass::Ack),
            (reply(ReplyMatch::No), None, "noise", data(false)),
            (
                reply(ReplyMatch::Last),
                None,
                "Error:bad",
                error("Error:bad"),
            ),
            // Unlisted commands complete on the acknowledgement only.
            (InFlight::Unlisted, None, "Ok", LineClass::Ack),
            (InFlight::Unlisted, None, "T:195", data(false)),
            (
                InFlight::Unlisted,
                None,
                "Unknown:Gcode!",
                error("Unknown:Gcode!"),
            ),
            (
                InFlight::Unlisted,
                Some(RoleDef::Report),
                "I0 V1",
                LineClass::Unsolicited,
            ),
            // Blank lines never matter.
            (ack(ReplyMatch::No), None, "  ", LineClass::Unsolicited),
        ];
        for (in_flight, note, line, expected) in cases {
            assert_eq!(
                classify(&w, in_flight, note, line),
                expected,
                "{in_flight:?} {note:?} {line:?}"
            );
        }
    }
}
