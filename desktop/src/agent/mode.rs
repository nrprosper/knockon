use agent_client_protocol::v1::schema::SessionModeState;

/// The mode in which an agent asks before it does something.
pub const ASKS_FIRST: &str = "default";

/// Modes in which an agent could write into the project without anybody seeing it first.
const NEVER_OFFERED: [&str; 2] = ["bypassPermissions", "dontAsk"];

/// How much an agent may do before it asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mode {
    pub id: String,
    pub name: String,
    pub about: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Modes {
    pub offered: Vec<Mode>,
    /// The id of the chosen one.
    pub current: String,
}

/// What Claude offers, for as long as no session has said so itself.
impl Default for Modes {
    fn default() -> Self {
        let mode = |id: &str, name: &str, about: &str| Mode {
            id: id.to_owned(),
            name: name.to_owned(),
            about: about.to_owned(),
        };
        Self {
            offered: vec![
                mode(ASKS_FIRST, "Manual", "Always ask before making changes"),
                mode(
                    "acceptEdits",
                    "Accept edits",
                    "Automatically accept all file edits",
                ),
                mode("plan", "Plan", "Create a plan before making changes"),
                mode("auto", "Auto", "Claude handles permission decisions"),
            ],
            current: ASKS_FIRST.to_owned(),
        }
    }
}

impl Modes {
    pub fn of(session: &SessionModeState) -> Self {
        let offered = session.available_modes.iter();
        let offered = offered.filter(|mode| !NEVER_OFFERED.contains(&&*mode.id.0));
        Self {
            offered: offered
                .map(|mode| Mode {
                    id: mode.id.0.to_string(),
                    name: mode.name.clone(),
                    about: mode.description.clone().unwrap_or_default(),
                })
                .collect(),
            current: session.current_mode_id.0.to_string(),
        }
    }

    pub fn is_offered(&self, id: &str) -> bool {
        self.offered.iter().any(|mode| mode.id == id)
    }

    pub fn name(&self) -> &str {
        let current = self.offered.iter().find(|mode| mode.id == self.current);
        current.map_or(&self.current, |mode| &mode.name)
    }

    /// The one after the current one, and after the last the first.
    pub fn next(&self) -> Option<&str> {
        let place = self.offered.iter().position(|mode| mode.id == self.current);
        let next = place.map_or(0, |place| (place + 1) % self.offered.len());
        self.offered.get(next).map(|mode| mode.id.as_str())
    }
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::v1::schema::SessionMode;

    use super::*;

    #[test]
    fn modes_that_never_ask_are_left_out() {
        let offered = ["default", "plan", "bypassPermissions", "dontAsk"];
        let offered = offered.map(|id| SessionMode::new(id, id)).to_vec();
        let modes = Modes::of(&SessionModeState::new("plan", offered));
        assert!(modes.is_offered("default") && modes.is_offered("plan"));
        assert!(!modes.is_offered("bypassPermissions") && !modes.is_offered("dontAsk"));
        assert_eq!(modes.offered.len(), 2);
    }

    #[test]
    fn the_last_mode_is_followed_by_the_first() {
        let mut modes = Modes::default();
        let mut seen = Vec::new();
        for _ in 0..5 {
            seen.push(modes.name().to_owned());
            modes.current = modes.next().unwrap().to_owned();
        }
        assert_eq!(seen, ["Manual", "Accept edits", "Plan", "Auto", "Manual"]);
    }
}
