use gpui_kit::App;
use gpui_kit::component::{Theme, ThemeRegistry};

/// The same colours as in the terminal, where each one always means the same.
const COLOURS: &str = include_str!("knockon.json");

pub fn init(cx: &mut App) {
    if let Err(error) = ThemeRegistry::global_mut(cx).load_themes_from_str(COLOURS) {
        eprintln!("knockon: the theme can't be read: {error}");
        return;
    }
    let themes = ThemeRegistry::global(cx).themes();
    let find = |name: &str| themes.get(name).cloned();
    let (dark, light) = (find("knockon dark"), find("knockon light"));
    Theme::update(cx, |theme| {
        theme.dark_theme = dark.unwrap_or_else(|| theme.dark_theme.clone());
        theme.light_theme = light.unwrap_or_else(|| theme.light_theme.clone());
    });
    Theme::sync_system_appearance(None, cx);
}
