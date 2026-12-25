use std::borrow::Cow;

use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::{AssetSource, Result, SharedString};

icon_assets!(
    Extra,
    [
        ExternalLink,
        FileDiff,
        FlaskConical,
        GitBranch,
        MessageSquare,
        Pencil,
        Route
    ]
);

/// The toolkit's own pictures and the few that only knockon shows.
pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match Extra.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut icons = Assets.list(path)?;
        icons.extend(Extra.list(path)?);
        Ok(icons)
    }
}
