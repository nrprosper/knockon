use knockon_protocol::{ClientMessage, Query, RequestId, Response};

/// What a question is about. A newer question replaces an older one about the same thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Topic {
    Definition,
    Places,
    /// Where the name in a list of usages is declared.
    Declaration,
    Describe,
    Symbols,
    Outline,
    Problems,
    Confirm,
    Trust,
    /// Whether the project's scripts and tests may run.
    Allowed,
    /// The tests of a file, to run one of them.
    Tests,
    Impact,
    Nest,
    /// What the commit that is being written would break.
    Commit,
    Signature,
    /// What a refactoring would change and break.
    Plan,
    /// Writes a refactoring. Never asked twice.
    Apply,
}

/// The questions that the daemon hasn't answered yet.
#[derive(Debug, Default)]
pub struct Questions {
    last_id: RequestId,
    open: Vec<(RequestId, Topic, Query)>,
    /// Asked too early, or lost with the daemon. They are sent once the project is loaded.
    held: Vec<(Topic, Query)>,
    is_ready: bool,
}

impl Questions {
    pub fn ask(&mut self, topic: Topic, query: Query) -> Vec<ClientMessage> {
        let mut messages = self.drop(topic);
        if !self.is_ready {
            self.held.push((topic, query));
            return messages;
        }
        self.last_id += 1;
        let id = self.last_id;
        self.open.push((id, topic, query.clone()));
        messages.push(ClientMessage::Request { id, query });
        messages
    }

    /// Forgets a question, and tells the daemon to stop working on it.
    pub fn drop(&mut self, topic: Topic) -> Vec<ClientMessage> {
        self.held.retain(|(held, _)| *held != topic);
        let is_same = |(_, open, _): &mut (RequestId, Topic, Query)| *open == topic;
        let old = self.open.extract_if(.., is_same);
        old.map(|(id, ..)| ClientMessage::Cancel { id }).collect()
    }

    /// Says what an answer is about, or nothing when nobody waits for it any more.
    pub fn settle(&mut self, id: RequestId, response: &Response) -> Option<Topic> {
        let index = self.open.iter().position(|(open, ..)| *open == id)?;
        let is_last = match response {
            Response::Usages(page) => page.last,
            Response::Problems(page) => page.last,
            Response::Impact(page) => page.last,
            Response::Nest(page) => page.last,
            // What it breaks comes after it.
            Response::Plan(_) => false,
            _ => true,
        };
        if is_last {
            return Some(self.open.swap_remove(index).1);
        }
        Some(self.open[index].1)
    }

    pub fn set_ready(&mut self, is_ready: bool) -> Vec<ClientMessage> {
        if self.is_ready == is_ready {
            return Vec::new();
        }
        self.is_ready = is_ready;
        if !is_ready {
            let lost = self
                .open
                .extract_if(.., |(_, topic, _)| *topic != Topic::Apply);
            self.held
                .extend(lost.map(|(_, topic, query)| (topic, query)));
            return Vec::new();
        }
        let held = std::mem::take(&mut self.held);
        held.into_iter()
            .flat_map(|(topic, query)| self.ask(topic, query))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbols(text: &str) -> Query {
        let text = text.to_owned();
        Query::Symbols { text }
    }

    #[test]
    fn a_newer_question_replaces_the_older_one() {
        let mut questions = Questions::default();
        questions.set_ready(true);
        assert_eq!(questions.ask(Topic::Symbols, symbols("a")).len(), 1);
        questions.ask(Topic::Trust, Query::Trust);
        let second = questions.ask(Topic::Symbols, symbols("ab"));
        assert_eq!(second[0], ClientMessage::Cancel { id: 1 });

        let answer = Response::Symbols {
            symbols: Vec::new(),
            is_partial: false,
        };
        assert_eq!(questions.settle(1, &answer), None);
        assert_eq!(questions.settle(3, &answer), Some(Topic::Symbols));
    }

    #[test]
    fn early_questions_wait_until_the_project_is_loaded() {
        let mut questions = Questions::default();
        assert!(questions.ask(Topic::Symbols, symbols("a")).is_empty());
        assert!(questions.ask(Topic::Symbols, symbols("ab")).is_empty());
        let sent = questions.set_ready(true);
        let query = symbols("ab");
        assert_eq!(sent, [ClientMessage::Request { id: 1, query }]);
        assert!(questions.set_ready(true).is_empty());
    }

    #[test]
    fn a_lost_question_is_asked_again() {
        let mut questions = Questions::default();
        questions.set_ready(true);
        questions.ask(Topic::Symbols, symbols("a"));
        assert!(questions.set_ready(false).is_empty());
        let query = symbols("a");
        let sent = questions.set_ready(true);
        assert_eq!(sent, [ClientMessage::Request { id: 2, query }]);
    }

    #[test]
    fn a_write_is_never_asked_twice_and_its_answer_still_counts() {
        let mut questions = Questions::default();
        questions.set_ready(true);
        questions.ask(Topic::Apply, Query::Apply { plan: 1 });
        questions.set_ready(false);
        assert!(questions.set_ready(true).is_empty());
        let failure = knockon_protocol::Failure {
            error: knockon_protocol::ErrorKind::InvalidRequest,
            message: String::new(),
        };
        let answer = Response::Failed(failure);
        assert_eq!(questions.settle(1, &answer), Some(Topic::Apply));
    }
}
