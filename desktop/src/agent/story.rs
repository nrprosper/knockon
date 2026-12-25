use std::path::PathBuf;

use agent_client_protocol::v1::schema::{
    ContentBlock, ContentChunk, SessionUpdate, StopReason, ToolCall, ToolCallId, ToolCallStatus,
    ToolCallUpdateFields, ToolKind,
};

/// What was said and done, in the order in which it happened.
#[derive(Default)]
pub struct Story {
    pub entries: Vec<Entry>,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    You(String),
    Agent(String),
    Step(Step),
    /// Something that knockon says itself.
    Note(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    id: ToolCallId,
    pub title: String,
    pub kind: ToolKind,
    pub status: ToolCallStatus,
    pub files: Vec<PathBuf>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    Thinking,
    Writing,
    /// Doing something with a tool.
    Busy,
}

/// Which row has to be drawn again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touched {
    Added,
    Grew(usize),
}

impl Story {
    pub fn is_running(&self) -> bool {
        self.state != State::Idle
    }

    pub fn say(&mut self, text: String) -> Touched {
        self.state = State::Thinking;
        self.add(Entry::You(text))
    }

    pub fn note(&mut self, text: impl Into<String>) -> Touched {
        self.add(Entry::Note(text.into()))
    }

    pub fn finish(&mut self, reason: StopReason) -> Option<Touched> {
        self.state = State::Idle;
        // Whatever still ran was given up.
        for entry in &mut self.entries {
            if let Entry::Step(step) = entry
                && step.is_open()
            {
                step.status = ToolCallStatus::Failed;
            }
        }
        let text = match reason {
            StopReason::EndTurn => return None,
            StopReason::Cancelled => "Stopped",
            StopReason::MaxTokens => "Stopped: the answer reached the agent's limit",
            StopReason::MaxTurnRequests => "Stopped: the agent took too many steps",
            StopReason::Refusal => "The agent refused to go on",
            _ => "Stopped",
        };
        Some(self.note(text))
    }

    pub fn update(&mut self, update: SessionUpdate) -> Option<Touched> {
        match update {
            SessionUpdate::AgentMessageChunk(chunk) => self.write(&chunk),
            SessionUpdate::AgentThoughtChunk(_) => {
                self.state = State::Thinking;
                None
            }
            SessionUpdate::ToolCall(call) => {
                self.state = State::Busy;
                Some(self.step(call))
            }
            SessionUpdate::ToolCallUpdate(update) => {
                let index = self.find(&update.tool_call_id)?;
                let Entry::Step(step) = &mut self.entries[index] else {
                    return None;
                };
                step.update(update.fields);
                if !step.is_open() {
                    self.state = State::Thinking;
                }
                Some(Touched::Grew(index))
            }
            _ => None,
        }
    }

    fn write(&mut self, chunk: &ContentChunk) -> Option<Touched> {
        let ContentBlock::Text(text) = &chunk.content else {
            return None;
        };
        if text.text.is_empty() {
            return None;
        }
        self.state = State::Writing;
        if let Some(Entry::Agent(said)) = self.entries.last_mut() {
            said.push_str(&text.text);
            return Some(Touched::Grew(self.entries.len() - 1));
        }
        Some(self.add(Entry::Agent(text.text.clone())))
    }

    fn step(&mut self, call: ToolCall) -> Touched {
        let known = self.find(&call.tool_call_id);
        let step = Entry::Step(Step {
            id: call.tool_call_id,
            title: call.title,
            kind: call.kind,
            status: call.status,
            files: call.locations.into_iter().map(|at| at.path).collect(),
        });
        match known {
            Some(index) => {
                self.entries[index] = step;
                Touched::Grew(index)
            }
            None => self.add(step),
        }
    }

    fn find(&self, id: &ToolCallId) -> Option<usize> {
        let is_it = |entry: &Entry| matches!(entry, Entry::Step(step) if step.id == *id);
        self.entries.iter().rposition(is_it)
    }

    fn add(&mut self, entry: Entry) -> Touched {
        self.entries.push(entry);
        Touched::Added
    }
}

impl Step {
    pub fn is_open(&self) -> bool {
        matches!(
            self.status,
            ToolCallStatus::Pending | ToolCallStatus::InProgress
        )
    }

    fn update(&mut self, fields: ToolCallUpdateFields) {
        self.kind = fields.kind.unwrap_or(self.kind);
        self.status = fields.status.unwrap_or(self.status);
        if let Some(title) = fields.title {
            self.title = title;
        }
        if let Some(locations) = fields.locations {
            self.files = locations.into_iter().map(|at| at.path).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::v1::schema::{TextContent, ToolCallUpdate};

    use super::*;

    fn said(text: &str) -> SessionUpdate {
        let text = ContentBlock::Text(TextContent::new(text));
        SessionUpdate::AgentMessageChunk(ContentChunk::new(text))
    }

    fn finished(id: &str) -> SessionUpdate {
        let fields = ToolCallUpdateFields::new()
            .status(ToolCallStatus::Completed)
            .title("Edited a.ts");
        SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(id.to_owned(), fields))
    }

    #[test]
    fn pieces_of_an_answer_become_one_message() {
        let mut story = Story::default();
        story.say("do it".to_owned());
        assert_eq!(story.update(said("Hel")), Some(Touched::Added));
        assert_eq!(story.update(said("lo")), Some(Touched::Grew(1)));
        let call = SessionUpdate::ToolCall(ToolCall::new("1", "Edit a.ts").kind(ToolKind::Edit));
        assert_eq!(story.update(call), Some(Touched::Added));
        assert_eq!(story.state, State::Busy);
        assert_eq!(story.update(said("Done")), Some(Touched::Added));
        assert_eq!(story.update(finished("1")), Some(Touched::Grew(2)));
        assert_eq!(story.update(finished("unknown")), None);

        assert_eq!(story.entries[1], Entry::Agent("Hello".to_owned()));
        let Entry::Step(step) = &story.entries[2] else {
            panic!("{:?}", story.entries[2]);
        };
        assert_eq!(step.title, "Edited a.ts");
        assert!(!step.is_open());
        assert_eq!(story.finish(StopReason::EndTurn), None);
        assert!(!story.is_running());
    }

    #[test]
    fn stopping_closes_open_steps() {
        let mut story = Story::default();
        let call = SessionUpdate::ToolCall(ToolCall::new("1", "Run tests"));
        story.update(call);
        assert_eq!(story.finish(StopReason::Cancelled), Some(Touched::Added));
        let Entry::Step(step) = &story.entries[0] else {
            panic!("{:?}", story.entries[0]);
        };
        assert_eq!(step.status, ToolCallStatus::Failed);
        assert_eq!(story.entries[1], Entry::Note("Stopped".to_owned()));
    }
}
