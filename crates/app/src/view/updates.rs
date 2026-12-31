//! The note that there is a new version, and the switch for it in the project menu.

use super::MainView;
use super::about::VERSION;
use super::project::data_folder;
use crate::system;
use editor::{Release, Updates};
use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use rust_i18n::t;
use std::time::SystemTime;

/// The default one never looks.
#[derive(Default)]
pub(super) struct NewVersions {
    updates: Option<Updates>,
    /// The user's choice, copied so that drawing never waits for the disk.
    wanted: bool,
    /// What the window tells about now.
    release: Option<Release>,
}

impl NewVersions {
    pub(super) fn new() -> Self {
        // A Flatpak is updated by the system.
        let updates = data_folder()
            .filter(|_| !system::is_flatpak())
            .map(|folder| Updates::new(&folder, VERSION));
        Self {
            wanted: updates.as_ref().is_some_and(Updates::wanted),
            updates,
            release: None,
        }
    }

    /// Whether the user wants to hear about new versions. `None` if this app never looks.
    pub(super) fn wanted(&self) -> Option<bool> {
        self.updates.as_ref().map(|_| self.wanted)
    }
}

impl MainView {
    pub(super) fn look_for_new_version(&mut self, cx: &mut Context<Self>) {
        let Some(updates) = self.updates.updates.clone() else {
            return;
        };
        let looking = cx
            .background_executor()
            .spawn(async move { updates.look(SystemTime::now()) });
        cx.spawn(async move |this, cx| {
            let release = looking.await;
            let _ = this.update(cx, |this, cx| {
                // It may have been switched off while the answer was on its way.
                if this.updates.wanted && release.is_some() {
                    this.updates.release = release;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn toggle_new_versions(&mut self, cx: &mut Context<Self>) {
        let Some(updates) = &self.updates.updates else {
            return;
        };
        self.updates.wanted = !self.updates.wanted;
        updates.set_wanted(self.updates.wanted);
        if self.updates.wanted {
            self.look_for_new_version(cx);
        } else {
            self.updates.release = None;
        }
        cx.notify();
    }

    /// Names the new version and offers its page, with the button that dismisses it.
    pub(super) fn new_version_notice(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Button)> {
        let release = self.updates.release.as_ref()?;
        let page = release.page();
        let go = Button::new("new-version-page")
            .label(t!("new_version_page").into_owned())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.open_url(&page);
                // Not dismissed: it is told again until it is installed.
                this.updates.release = None;
                cx.notify();
            }));
        let dismiss = Button::new("dismiss-version")
            .ghost()
            .small()
            .icon(IconName::X)
            .tooltip(t!("new_version_dismiss").into_owned())
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(release) = this.updates.release.take()
                    && let Some(updates) = &this.updates.updates
                {
                    updates.dismiss(&release);
                }
                cx.notify();
            }));
        let notice = div()
            .flex()
            .items_center()
            .gap_3()
            .child(t!("new_version", version = release.version()).into_owned())
            .child(go);
        Some((notice.into_any_element(), dismiss))
    }
}
