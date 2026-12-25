mod blame;
mod branches;
mod changes;
mod code;
mod commits;
mod finder;
mod findings;
mod history;
mod impact;
mod nest;
mod places;
mod preview;
mod problems;
mod run;
mod signature;

use knockon_protocol::Location;
use ratatui::layout::{Constraint, Layout, Rect};

use crate::effect::Effect;
use crate::widgets::Pane;

pub use blame::BlamePage;
pub use branches::{Branches, distance};
pub use changes::{Changes, letter};
pub use code::CodePage;
pub use finder::Finder;
pub use findings::Findings;
pub use history::History;
pub use impact::Impact;
pub use nest::Nest;
pub use places::PlacesPage;
pub use preview::PreviewPage;
pub use problems::Problems;
pub use run::Run;
pub use signature::SignaturePage;

const NARROW: u16 = 80;

/// Which half of a screen the keys go to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    #[default]
    List,
    Detail,
}

/// Goes from a line of a diff to the same line of the code.
fn open_code(pane: &Pane) -> Vec<Effect> {
    let place = pane.place().map(|(file, line)| Location {
        file: file.to_owned(),
        line,
        column: 1,
    });
    place.map(Effect::Open).into_iter().collect()
}

/// A list beside its detail. Narrow terminals show only the half in use.
fn halves(area: Rect, list_percent: u16, focus: Focus) -> [Rect; 2] {
    let nothing = Rect { width: 0, ..area };
    if area.width >= NARROW {
        let list = Constraint::Percentage(list_percent);
        return Layout::horizontal([list, Constraint::Min(0)]).areas(area);
    }
    match focus {
        Focus::List => [area, nothing],
        Focus::Detail => [nothing, area],
    }
}
