//! Decides in what resolution the preview is composed during playback: smaller when
//! pictures are dropped, larger again when there is room. Only drops tell how busy the
//! machine is, as most of the work on a picture, showing it, happens outside the editor.
//!
//! Everything is counted in pictures of the preview, 30 to the second.

use crate::Size;

/// The resolutions, as parts of the full one: 1080p, 720p and 540p.
const STEPS: [(u32, u32); 3] = [(1, 1), (2, 3), (1, 2)];
/// Right after playback begins or the resolution changes, drops say nothing about it.
const SETTLING: u64 = 15;
/// Drops are judged over this much of the film.
const WINDOW: u64 = 300;
/// This often pictures may be missing within a window before the resolution is lowered:
/// more often is more than the 1 % of dropped pictures the preview is allowed.
const TOLERATED: u32 = 3;
/// A window counts towards raising the resolution with this many gaps at most. Fewer than
/// are tolerated, so that a machine at the limit does not go up and down.
const CALM: u32 = 1;
/// A raised resolution has to last this many windows, or the next try waits longer.
const TRIAL: u32 = 3;
/// The most calm windows in a row that are asked for before another try: over 5 minutes.
const PATIENCE: u32 = 32;

/// The resolution of the preview during playback, judged by the pictures it drops.
#[derive(Debug, Clone)]
pub struct PreviewQuality {
    /// Index into `STEPS`.
    step: usize,
    settling: u64,
    /// The pictures of the film in the window so far, and how often some were missing.
    window: u64,
    gaps: u32,
    /// Calm windows in a row, and how many are needed to raise the resolution.
    calm: u32,
    patience: u32,
    /// How many more windows a raised resolution is on trial.
    trial: u32,
}

impl Default for PreviewQuality {
    fn default() -> PreviewQuality {
        PreviewQuality {
            step: 0,
            settling: SETTLING,
            window: 0,
            gaps: 0,
            calm: 0,
            patience: 1,
            trial: 0,
        }
    }
}

impl PreviewQuality {
    /// Playback begins, or goes on somewhere else.
    pub fn start(&mut self) {
        self.settling = SETTLING;
    }

    /// A picture was shown during playback, after `dropped` ones that were not.
    pub fn picture(&mut self, dropped: u64) {
        if self.settling > 0 {
            self.settling = self.settling.saturating_sub(dropped + 1);
            return;
        }
        self.window += dropped + 1;
        self.gaps += u32::from(dropped > 0);
        if self.gaps > TOLERATED {
            self.lower();
        } else if self.window >= WINDOW {
            self.calm = if self.gaps <= CALM { self.calm + 1 } else { 0 };
            self.trial = self.trial.saturating_sub(1);
            self.window = 0;
            self.gaps = 0;
            if self.calm >= self.patience && self.step > 0 {
                self.step -= 1;
                self.trial = TRIAL;
                self.change();
            }
        }
    }

    /// The size to compose in, of a picture that is `full` in full quality.
    pub fn reduce(&self, full: Size) -> Size {
        let (part, of) = STEPS[self.step];
        let side = |full: u32| {
            if part == of {
                full
            } else {
                // Even, as video sizes are.
                ((full * part + of) / (2 * of) * 2).max(2)
            }
        };
        Size {
            width: side(full.width),
            height: side(full.height),
        }
    }

    fn lower(&mut self) {
        if self.trial > 0 {
            self.patience = (self.patience * 2).min(PATIENCE);
            self.trial = 0;
        }
        self.step = (self.step + 1).min(STEPS.len() - 1);
        self.change();
    }

    fn change(&mut self) {
        self.settling = SETTLING;
        self.window = 0;
        self.gaps = 0;
        self.calm = 0;
    }
}
