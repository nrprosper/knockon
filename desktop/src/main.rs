use std::path::PathBuf;
use std::process::ExitCode;
use std::{env, io};

use gpui_kit::component::TitleBar;
use gpui_kit::{App, AppContext as _, WindowBounds, WindowOptions, px, size};
use knockon_desktop::project::Project;
use knockon_desktop::theme;
use knockon_desktop::window::{self, Desk};

const HELP: &str = "\
knockon-desktop runs a coding agent on a copy of your project,
and shows what its work breaks before you take it over.

Usage:
  knockon-desktop [FOLDER]    open the project that contains FOLDER
  knockon-desktop --version   show the version";

fn main() -> ExitCode {
    let folder = env::args_os().nth(1);
    if folder.as_ref().is_some_and(|word| word == "--help") {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if folder.as_ref().is_some_and(|word| word == "--version") {
        println!("knockon-desktop {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    match open(folder.map(PathBuf::from)) {
        Ok(project) => {
            show(project);
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("knockon: {error}");
            ExitCode::FAILURE
        }
    }
}

fn open(folder: Option<PathBuf>) -> io::Result<Project> {
    let folder = match folder {
        Some(folder) => folder,
        None => env::current_dir()?,
    };
    Project::open(&folder)
}

fn show(project: Project) {
    let app = gpui_kit::application().with_assets(theme::Icons);
    app.run(move |cx: &mut App| {
        window::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1440.), px(880.)), cx)),
            window_min_size: Some(size(px(960.), px(560.))),
            app_id: Some("knockon".into()),
            ..TitleBar::window_options()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Desk::new(project, window, cx))
        })
        .detach();
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
