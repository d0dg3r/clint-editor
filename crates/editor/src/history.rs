//! Undo and redo: copies of the whole project from before each step.
//!
//! Every edit is recorded here, so a new one needs nothing of its own to be undone.

use crate::Size;
use crate::project::Project;
use std::path::Path;

#[derive(Default)]
pub(crate) struct History {
    past: Vec<Project>,
    future: Vec<Project>,
    /// The project from before a step that is still being made.
    open: Option<Project>,
}

impl History {
    /// Notes a change that turned `before` into `now`.
    pub(crate) fn record(&mut self, before: Project, now: &Project) {
        // Within an open step the project from its beginning is already kept.
        if self.open.is_none() && before != *now {
            self.past.push(before);
            self.future.clear();
        }
    }

    pub(crate) fn begin(&mut self, now: &Project) {
        self.open.get_or_insert_with(|| now.clone());
    }

    pub(crate) fn end(&mut self, now: &Project) {
        if let Some(before) = self.open.take() {
            self.record(before, now);
        }
    }

    /// Gives up the open step: `now` is as it was before it. `false` if there is none.
    pub(crate) fn cancel(&mut self, now: &mut Project) -> bool {
        let Some(mut before) = self.open.take() else {
            return false;
        };
        before.keep_names_of(now);
        *now = before;
        true
    }

    /// Makes every kept state use the original at its new place, see `Project::relocate`.
    pub(crate) fn relocate(&mut self, from: &Path, to: &Path, shape: Option<Size>) {
        for kept in self.past.iter_mut().chain(&mut self.future) {
            kept.relocate(from, to, shape);
        }
        if let Some(kept) = &mut self.open {
            kept.relocate(from, to, shape);
        }
    }

    /// Every state that is kept for undo and redo.
    pub(crate) fn kept(&self) -> impl Iterator<Item = &Project> {
        self.past.iter().chain(&self.future).chain(&self.open)
    }

    /// What a film that is empty now held before it was emptied, step by step or at once: the
    /// fullest state on the way here. `None` if it was not emptied in this session.
    pub(crate) fn before_empty(&self) -> Option<&Project> {
        // Undo leaves the states behind it to redo, everything else in the past.
        let undone = self.future.last().is_some_and(|state| !state.is_empty());
        let way = if undone { &self.future } else { &self.past };
        let mut fullest = None;
        let mut most = 0;
        for state in way.iter().rev() {
            let count = state.item_count();
            if count < most {
                break;
            }
            if count > most {
                fullest = Some(state);
                most = count;
            }
        }
        fullest
    }

    pub(crate) fn can_undo(&self, now: &Project) -> bool {
        !self.past.is_empty() || self.open.as_ref().is_some_and(|before| before != now)
    }

    pub(crate) fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub(crate) fn undo(&mut self, now: &mut Project) -> bool {
        self.end(now);
        Self::step(&mut self.past, &mut self.future, now)
    }

    pub(crate) fn redo(&mut self, now: &mut Project) -> bool {
        self.end(now);
        Self::step(&mut self.future, &mut self.past, now)
    }

    fn step(from: &mut Vec<Project>, to: &mut Vec<Project>, now: &mut Project) -> bool {
        let Some(mut project) = from.pop() else {
            return false;
        };
        project.keep_names_of(now);
        to.push(std::mem::replace(now, project));
        true
    }
}
