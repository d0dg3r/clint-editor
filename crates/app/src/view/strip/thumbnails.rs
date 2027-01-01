//! The pictures on the clips. They are made one at a time in the background; what is not
//! ready yet is asked for again by the next drawing of the strip.

use super::Scale;
use crate::view::preview::render_image;
use crate::view::{MainView, lock};
use editor::{ClipKind, Look, PlacedClip, ShownPart, Size, Thumbnails, TitleCard};
use gpui_kit::*;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Pictures that are not on screen are dropped when there are more than this.
const KEPT: usize = 200;
/// Source times are rounded to this, so that small changes of scale need no new pictures.
const STEP: u64 = 250;

/// What a picture is of.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Subject {
    Source(PathBuf),
    Card(TitleCard),
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    subject: Subject,
    millis: u64,
    /// Quarter turns of the clip.
    rotation: u8,
    shown: ShownPart,
    size: (u32, u32),
    look: Look,
}

pub struct Cache {
    maker: Option<Arc<Mutex<Thumbnails>>>,
    /// `None` for a picture that cannot be made.
    pictures: HashMap<Key, Option<Arc<RenderImage>>>,
    /// What the current drawing shows or waits for, and of that the missing ones in order.
    used: HashSet<Key>,
    missing: Vec<Key>,
    working: bool,
    /// While a slider is dragged, pictures with the look of each step are not worth making.
    pub paused: bool,
}

impl Cache {
    pub fn new(maker: Option<Thumbnails>) -> Cache {
        Cache {
            maker: maker.map(|maker| Arc::new(Mutex::new(maker))),
            pictures: HashMap::new(),
            used: HashSet::new(),
            missing: Vec::new(),
            working: false,
            paused: false,
        }
    }

    /// Forgets which pictures could not be made, for when files may be readable again.
    pub fn retry_failed(&mut self) {
        self.pictures.retain(|_, picture| picture.is_some());
    }

    /// Starts a drawing of the strip.
    pub fn begin(&mut self) {
        self.used.clear();
        self.missing.clear();
    }

    /// The pictures that fill this width with a part of a clip's source, each showing the
    /// source where it lies, turned and looking as the clip does. `scale` is that of the
    /// source.
    pub fn tiles(
        &mut self,
        clip: &PlacedClip,
        content: Range<Duration>,
        (width, height): (Pixels, Pixels),
        // The part of the width that is seen; no pictures are made for the rest.
        seen: Range<Pixels>,
        scale: Scale,
        window: &Window,
    ) -> Vec<Div> {
        let (kind, rotation, look) = (&clip.kind, clip.rotation, clip.look);
        let shown = clip.shown;
        let subject = match kind {
            ClipKind::TitleCard(card) => Subject::Card(card.clone()),
            _ => match kind.source() {
                Some(source) => Subject::Source(source.to_owned()),
                None => return Vec::new(),
            },
        };
        // A photo or title card is the same picture at every time.
        let still = !matches!(kind, ClipKind::Video { .. });
        let tile = height * (16. / 9.);
        let pixels = |length: Pixels| (f32::from(length) * window.scale_factor()).round() as u32;
        let count = (width / tile).ceil() as usize;
        let first = (seen.start / tile).max(0.) as usize;
        let end = (seen.end / tile).ceil().max(0.) as usize;
        (first..count.min(end))
            .map(|i| {
                let left = tile * i as f32;
                let last = content.end.saturating_sub(Duration::from_millis(STEP));
                let time = (content.start + scale.time(left)).min(last).as_millis() as u64;
                let key = Key {
                    subject: subject.clone(),
                    millis: if still { 0 } else { time / STEP * STEP },
                    rotation,
                    shown,
                    size: (pixels(tile), pixels(height)),
                    look,
                };
                let place = div().absolute().top_0().left(left).w(tile).h(height);
                match self.picture(key) {
                    Some(picture) => place.child(img(picture).size_full()),
                    None => place,
                }
            })
            .collect()
    }

    /// The picture for a key, or until it is made the nearest one of the same source.
    fn picture(&mut self, key: Key) -> Option<Arc<RenderImage>> {
        self.used.insert(key.clone());
        if let Some(picture) = self.pictures.get(&key) {
            return picture.clone();
        }
        let nearest = self
            .pictures
            .iter()
            .filter(|(other, picture)| {
                other.subject == key.subject && other.rotation == key.rotation && picture.is_some()
            })
            // Better the right look than the right moment, and better the right effect than
            // none, as when a slider has just been moved. Another shown part is better than
            // nothing, while a frame is dragged.
            .min_by_key(|(other, _)| {
                let look = (other.look != key.look, other.look.effect != key.look.effect);
                (
                    other.shown != key.shown,
                    look,
                    other.millis.abs_diff(key.millis),
                )
            })
            .map(|(other, picture)| (other.clone(), picture.clone()));
        if !self.missing.contains(&key) {
            self.missing.push(key);
        }
        let (other, picture) = nearest?;
        self.used.insert(other);
        picture
    }

    /// Ends a drawing: releases what is no longer needed and has the next picture made.
    pub fn finish(&mut self, window: &mut Window, cx: &mut Context<MainView>) {
        if self.pictures.len() > KEPT {
            let used = &self.used;
            self.pictures.retain(|key, picture| {
                let keep = used.contains(key);
                if !keep
                    && let Some(picture) = picture.take()
                    && let Err(error) = window.drop_image(picture)
                {
                    editor::fault("cannot release a thumbnail", error);
                }
                keep
            });
        }
        let Some(maker) = self.maker.clone() else {
            return;
        };
        if self.paused || self.working || self.missing.is_empty() {
            return;
        }
        let key = self.missing.remove(0);
        self.working = true;
        let task = cx.background_executor().spawn(async move {
            let size = Size {
                width: key.size.0,
                height: key.size.1,
            };
            let time = Duration::from_millis(key.millis);
            let picture = match &key.subject {
                Subject::Source(source) => {
                    lock(&maker).picture(source, time, key.rotation, key.shown, key.look, size)
                }
                Subject::Card(card) => lock(&maker).title_card(card, size),
            };
            let picture = picture
                .map_err(|error| editor::fault("thumbnail", error))
                .ok()
                .and_then(render_image);
            (key, picture)
        });
        cx.spawn(async move |this, cx| {
            let (key, picture) = task.await;
            this.update(cx, |this, cx| {
                this.strip.thumbnails.working = false;
                this.strip.thumbnails.pictures.insert(key, picture);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
