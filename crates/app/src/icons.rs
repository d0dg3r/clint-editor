//! The icons in the program: those of the components, and the ones named here. They are
//! Lucide icons that come with the component library.

use gpui_kit::assets::{Assets, icon_assets};
use gpui_kit::*;
use std::borrow::Cow;

icon_assets!(
    Own,
    [
        Captions,
        Clapperboard,
        Film,
        ImagePlus,
        Layers2,
        Mic,
        Music,
        Redo2,
        RotateCw,
        SkipBack,
        SquareSplitHorizontal,
        Trash,
        Type,
        Undo2,
        X
    ]
);

pub struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match Own.load(path)? {
            Some(icon) => Ok(Some(icon)),
            None => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut names = Own.list(path)?;
        names.extend(Assets.list(path)?);
        Ok(names)
    }
}
