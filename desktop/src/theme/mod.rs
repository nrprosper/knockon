mod icons;

pub use icons::Icons;

use std::env;

use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::{App, Window};

/// Close to the dark and the light scheme of JetBrains IDEs. Each colour always means the same.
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
    follow_system(None, cx);
}

/// Dark or light like the system, unless `KNOCKON_THEME` says which.
pub fn follow_system(window: Option<&mut Window>, cx: &mut App) {
    match env::var("KNOCKON_THEME").as_deref() {
        Ok("light") => Theme::change(ThemeMode::Light, window, cx),
        Ok("dark") => Theme::change(ThemeMode::Dark, window, cx),
        _ => Theme::sync_system_appearance(window, cx),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::COLOURS;

    fn light(colour: &Value) -> f64 {
        let colour = u32::from_str_radix(&colour.as_str().unwrap()[1..], 16).unwrap();
        let part = |shift: u32| {
            let part = f64::from(colour >> shift & 0xff) / 255.;
            if part <= 0.04045 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    }

    fn contrast(one: &Value, other: &Value) -> f64 {
        let (one, other) = (light(one), light(other));
        (one.max(other) + 0.05) / (one.min(other) + 0.05)
    }

    #[test]
    fn every_text_is_readable_on_every_panel() {
        let themes: Value = serde_json::from_str(COLOURS).unwrap();
        for theme in themes["themes"].as_array().unwrap() {
            let colours = &theme["colors"];
            for text in [
                "foreground",
                "muted.foreground",
                "danger.background",
                "success.background",
                "link",
            ] {
                for panel in ["background", "title_bar.background", "muted.background"] {
                    let found = contrast(&colours[text], &colours[panel]);
                    assert!(
                        found >= 4.5,
                        "{}: {text} on {panel} is {found:.1}",
                        theme["name"]
                    );
                }
            }
            let syntax = theme["highlight"]["syntax"].as_object().unwrap();
            for (name, style) in syntax {
                let found = contrast(&style["color"], &colours["background"]);
                assert!(found >= 4.5, "{}: {name} is {found:.1}", theme["name"]);
            }
        }
    }
}
