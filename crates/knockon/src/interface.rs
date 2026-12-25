use std::io;
use std::path::Path;

use knockon_client::Client;

use crate::arguments::LEAD;
use crate::launch::daemon_of;

pub fn run(root: &Path) -> io::Result<()> {
    let (endpoint, launch) = daemon_of(root);
    // This path still works after knockon was updated on disk.
    let starter = ["/proc/self/exe", LEAD].map(Into::into).to_vec();
    knockon_tui::run(root, starter, |on_event| {
        Client::start(endpoint, "tui", launch, on_event)
    })
}
