//! The waveforms of the sounds. A whole file is read for one, so they are made one at a time
//! in the background; a sound is drawn without one until then.

use crate::view::{MainView, lock};
use editor::{PEAKS_PER_SECOND, Waveform, Waveforms};
use gpui_kit::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Cache {
    maker: Option<Arc<Mutex<Waveforms>>>,
    /// `None` for a file that has none.
    made: HashMap<PathBuf, Option<Arc<Waveform>>>,
    working: bool,
}

impl Cache {
    pub fn new(maker: Option<Waveforms>) -> Cache {
        Cache {
            maker: maker.map(|maker| Arc::new(Mutex::new(maker))),
            made: HashMap::new(),
            working: false,
        }
    }

    /// Forgets which could not be made, for when files may be readable again.
    pub fn retry_failed(&mut self) {
        self.made.retain(|_, waveform| waveform.is_some());
    }

    /// The waveform of a source. Has it made if it is not there yet.
    pub fn get(&mut self, source: &Path, cx: &mut Context<MainView>) -> Option<Arc<Waveform>> {
        if let Some(waveform) = self.made.get(source) {
            return waveform.clone();
        }
        let maker = self.maker.clone()?;
        if self.working {
            return None;
        }
        self.working = true;
        let source = source.to_owned();
        let task = cx.background_executor().spawn(async move {
            let waveform = lock(&maker).of(&source);
            (source, waveform.map(Arc::new))
        });
        cx.spawn(async move |this, cx| {
            let (source, waveform) = task.await;
            this.update(cx, |this, cx| {
                this.strip.waveforms.working = false;
                this.strip.waveforms.made.insert(source, waveform);
                cx.notify();
            })
            .ok();
        })
        .detach();
        None
    }
}

/// Draws the part of a waveform from `from` on, as bars that fill the element: one pixel of
/// its width is `per_pixel` of the source.
pub fn drawing(
    waveform: Arc<Waveform>,
    from: Duration,
    per_pixel: Duration,
    color: Hsla,
) -> impl IntoElement {
    const BAR: f32 = 2.;
    let paint = move |bounds: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
        let peak_at = |x: f32| {
            let time = from + per_pixel.mul_f32(x);
            (time.as_secs_f64() * f64::from(PEAKS_PER_SECOND)) as usize
        };
        let width = f32::from(bounds.size.width);
        let height = f32::from(bounds.size.height);
        // Only the bars in sight: zoomed in, the element is far wider than the window.
        let seen = window.content_mask().bounds;
        let from_bar = (f32::from(seen.left() - bounds.left()) / BAR).max(0.) as usize;
        let to_bar = (f32::from(seen.right() - bounds.left()) / BAR).max(0.) as usize + 1;
        for bar in from_bar..to_bar.min((width / BAR) as usize) {
            let x = bar as f32 * BAR;
            let first = peak_at(x);
            let last = peak_at(x + BAR).max(first + 1).min(waveform.peaks.len());
            let Some(peaks) = waveform.peaks.get(first..last) else {
                break;
            };
            let loudest = peaks.iter().copied().fold(0., f32::max);
            let tall = (loudest * height).max(1.);
            let corner = point(
                bounds.left() + px(x),
                bounds.top() + px((height - tall) / 2.),
            );
            window.paint_quad(fill(
                Bounds::new(corner, size(px(BAR - 0.5), px(tall))),
                color,
            ));
        }
    };
    canvas(|_, _, _| (), paint).size_full()
}
