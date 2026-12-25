mod blame;
mod branches;
mod changes;
mod commits;
mod history;

use ratatui::layout::{Constraint, Layout, Rect};

pub use blame::BlamePage;
pub use branches::{Branches, distance};
pub use changes::{Changes, letter};
pub use history::History;

const NARROW: u16 = 80;

/// Which half of a screen the keys go to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    #[default]
    List,
    Detail,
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
