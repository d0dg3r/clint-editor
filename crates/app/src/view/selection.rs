//! What is selected: one thing, several or none. Ctrl+click adds and removes, Shift+click
//! takes the clips in between. Most of the window works on one thing alone and asks for
//! `single`.

use super::MainView;
use editor::{ClipId, Item};
use gpui_kit::*;
use rust_i18n::t;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Selection {
    /// Without repetitions.
    items: Vec<Item>,
    /// The thing clicked last, from which Shift+click reaches.
    clicked: Option<Item>,
}

impl Selection {
    /// The thing selected, if it is exactly one.
    pub(super) fn single(&self) -> Option<Item> {
        match self.items[..] {
            [item] => Some(item),
            _ => None,
        }
    }

    pub(super) fn contains(&self, item: Item) -> bool {
        self.items.contains(&item)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(super) fn items(&self) -> &[Item] {
        &self.items
    }

    /// Selects this and nothing else.
    pub(super) fn set(&mut self, item: Option<Item>) {
        self.items = item.into_iter().collect();
        self.clicked = item;
    }

    /// Selects these clips and nothing else.
    pub(super) fn set_clips(&mut self, clips: &[ClipId]) {
        self.items = clips.iter().map(|&clip| Item::Clip(clip)).collect();
        self.clicked = self.items.first().copied();
    }

    fn toggle(&mut self, item: Item) {
        if self.contains(item) {
            self.items.retain(|selected| *selected != item);
        } else {
            self.items.push(item);
        }
        self.clicked = Some(item);
    }

    /// The clips from the one clicked last up to this one, or this one alone if no clip was.
    /// `order` is the main track.
    fn reach(&mut self, to: ClipId, order: &[ClipId]) {
        let place = |id: ClipId| order.iter().position(|clip| *clip == id);
        let from = match self.clicked {
            Some(Item::Clip(from)) => place(from),
            _ => None,
        };
        let (Some(from), Some(end)) = (from, place(to)) else {
            self.set(Some(Item::Clip(to)));
            return;
        };
        let range = &order[from.min(end)..=from.max(end)];
        self.items = range.iter().map(|&clip| Item::Clip(clip)).collect();
    }

    /// Forgets what is not in the film any more.
    pub(super) fn retain(&mut self, keep: impl Fn(Item) -> bool) {
        self.items.retain(|&item| keep(item));
        self.clicked = self.clicked.filter(|&item| keep(item));
    }
}

/// Whether Ctrl or Shift is held, with which a click beside the items keeps the selection.
pub(super) fn extending(modifiers: Modifiers) -> bool {
    modifiers.secondary() || modifiers.shift
}

impl MainView {
    /// Forgets the cuts that have no transition: there is nothing to delete there, so they
    /// cannot be selected along with other things.
    fn leave_empty_cuts(&mut self) {
        let layout = &self.layout;
        self.selection.retain(|item| match item {
            Item::Transition(id) => layout.clip(id).is_some_and(|c| c.transition.is_some()),
            _ => true,
        });
    }

    /// Forgets what is not in the film any more, after it has changed.
    pub(super) fn leave_gone_items(&mut self) {
        let layout = &self.layout;
        self.selection.retain(|item| match item {
            Item::Clip(id) => layout.clip(id).is_some(),
            Item::Text(id) => layout.text(id).is_some(),
            Item::Sound(id) => layout.sound(id).is_some(),
            // Gone with its clip, or because no clip follows any more.
            Item::Transition(id) => layout.longest_transition(id).is_some(),
            Item::Overlay(id) => layout.overlay(id).is_some(),
        });
        if self.selection.items().len() > 1 {
            self.leave_empty_cuts();
        }
    }

    /// The mouse was pressed on something that can be selected. With Ctrl, or Shift on a
    /// clip, the selection is changed at once and the press goes no further, so that it
    /// neither drags nor moves the playhead. Call in the capture phase.
    pub(super) fn extend_press(
        &mut self,
        item: Item,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.modifiers;
        let to_clip = match item {
            Item::Clip(id) if modifiers.shift && !modifiers.secondary() => Some(id),
            _ if modifiers.secondary() => None,
            _ => return,
        };
        if event.button != MouseButton::Left {
            return;
        }
        cx.stop_propagation();
        self.end_adjusting(window, cx);
        // Keys such as Delete are meant for the selection now.
        window.focus(&self.focus, cx);
        self.leave_empty_cuts();
        match to_clip {
            Some(clip) => {
                let order: Vec<ClipId> = self.layout.clips.iter().map(|c| c.id).collect();
                self.selection.reach(clip, &order);
            }
            None => {
                self.selection.toggle(item);
                self.leave_empty_cuts();
            }
        }
        cx.notify();
    }

    /// The clips that several selected things stand for. If something else is among them,
    /// the user is told and `None` returned, so that nothing is done with only a part.
    pub(super) fn selected_clips(&mut self, cx: &mut Context<Self>) -> Option<Vec<ClipId>> {
        let clips = self.layout.clips_carrying(self.selection.items());
        if clips.is_none() {
            self.message = Some(t!("only_clips_together").into_owned());
            cx.notify();
        }
        clips
    }

    /// Selects the clips that were not there `before`, if there are any.
    pub(super) fn select_new_clips(&mut self, before: &HashSet<ClipId>, cx: &mut Context<Self>) {
        let new: Vec<ClipId> = (self.layout.clips.iter().map(|c| c.id))
            .filter(|id| !before.contains(id))
            .collect();
        if !new.is_empty() {
            self.selection.set_clips(&new);
            cx.notify();
        }
    }

    pub(super) fn select_all_clips(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self.layout.clips.first().map(|clip| clip.id) else {
            return;
        };
        let order: Vec<ClipId> = self.layout.clips.iter().map(|c| c.id).collect();
        self.selection.set(Some(Item::Clip(first)));
        self.selection.reach(order[order.len() - 1], &order);
        cx.notify();
    }
}
