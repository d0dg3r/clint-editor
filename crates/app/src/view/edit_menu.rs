//! The menu of the right mouse button in a text field. The component library's own has no
//! German.

use gpui_kit::base::input::{Copy, Cut, Paste, SelectAll};
use gpui_kit::component::native_menu::NativeMenu;
use rust_i18n::t;

pub fn edit_menu(menu: NativeMenu) -> NativeMenu {
    menu.menu(t!("cut").into_owned(), Box::new(Cut))
        .menu(t!("copy").into_owned(), Box::new(Copy))
        .menu(t!("paste").into_owned(), Box::new(Paste))
        .separator()
        .menu(t!("select_all").into_owned(), Box::new(SelectAll))
}
