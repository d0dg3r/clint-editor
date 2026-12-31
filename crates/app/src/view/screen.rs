//! What the window shows, in three layers: the picture of the film at the bottom, the
//! interface over it, and what moves with playback on top. While the film plays, only the
//! outer two are drawn anew for each picture and the interface is kept as it was drawn:
//! building all of it takes longer than a picture lasts on a slow notebook.

use super::MainView;
use crate::transport::clock;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// From the playhead to where its line stands, from the left of the lane it crosses.
type Position = Box<dyn Fn(Duration) -> Option<Pixels>>;

/// Where the interface left room for the other two layers when it was last drawn.
#[derive(Clone, Default)]
pub struct Places(Rc<Inner>);

#[derive(Default)]
struct Inner {
    preview: Cell<Option<Bounds<Pixels>>>,
    clock: Cell<Option<Bounds<Pixels>>>,
    lines: RefCell<Vec<(Bounds<Pixels>, Position)>>,
}

impl Places {
    /// Forgets all places, before the interface is drawn anew.
    pub fn clear(&self) {
        self.0.preview.set(None);
        self.0.clock.set(None);
        self.0.lines.borrow_mut().clear();
    }

    /// Fills its parent, which is where the preview goes.
    pub fn preview(&self) -> impl IntoElement + use<> {
        let places = self.0.clone();
        room(move |bounds| places.preview.set(Some(bounds)))
    }

    /// Fills its parent, which is where the time of the playhead goes.
    pub fn clock(&self) -> impl IntoElement + use<> {
        let places = self.0.clone();
        room(move |bounds| places.clock.set(Some(bounds)))
    }

    /// Fills its parent, which the playhead crosses `at` pixels from its left.
    pub fn playhead<F>(&self, at: F) -> impl IntoElement + use<F>
    where
        F: Fn(Duration) -> Option<Pixels> + 'static,
    {
        let places = self.0.clone();
        room(move |bounds| places.lines.borrow_mut().push((bounds, Box::new(at))))
    }
}

fn room(place: impl FnOnce(Bounds<Pixels>) + 'static) -> impl IntoElement {
    canvas(move |bounds, _, _| place(bounds), |_, _, _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

pub struct Screen {
    main: Entity<MainView>,
    /// The player is asked for its next picture with the next frame of the window.
    following: bool,
}

impl Screen {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Screen {
        Screen {
            main: cx.new(|cx| MainView::new(window, cx)),
            following: false,
        }
    }

    /// Asks the player for pictures, once per frame of the window and for as long as there
    /// are any to come.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.following || !self.main.read(cx).expects_pictures() {
            return;
        }
        self.following = true;
        cx.on_next_frame(window, |this, window, cx| {
            this.following = false;
            if this
                .main
                .update(cx, |main, cx| main.follow_player(window, cx))
            {
                cx.notify();
            }
            this.follow(window, cx);
        });
    }
}

impl Render for Screen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow(window, cx);
        let main = self.main.read(cx);
        let (playing, playhead) = (main.is_playing(), main.playhead);
        let places = main.places.clone();
        let picture = main.preview.picture();
        let below = {
            let places = places.clone();
            layer(
                |_, _| (),
                move |(), window, cx| {
                    if let Some(bounds) = places.0.preview.get() {
                        paint_preview(bounds, picture, window, cx);
                    }
                },
            )
        };
        let above = layer(
            {
                let places = places.clone();
                move |window, cx| {
                    let bounds = places.0.clock.get()?;
                    let mut time = div()
                        .w(bounds.size.width)
                        .flex()
                        .justify_end()
                        .child(clock(playhead))
                        .into_any_element();
                    time.prepaint_as_root(bounds.origin, bounds.size.into(), window, cx);
                    Some(time)
                }
            },
            move |time: Option<AnyElement>, window, cx| {
                if let Some(mut time) = time {
                    time.paint(window, cx);
                }
                let colour = cx.theme().foreground;
                for (bounds, at) in places.0.lines.borrow().iter() {
                    let Some(x) = at(playhead) else { continue };
                    let line = Bounds {
                        origin: point(bounds.left() + x - px(1.), bounds.top()),
                        size: size(px(2.), bounds.size.height),
                    };
                    window.paint_quad(fill(line.intersect(bounds), colour));
                }
            },
        );
        let main = AnyView::from(self.main.clone());
        div()
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(below)
            .child(if playing {
                main.cached(StyleRefinement::default().size_full())
                    .into_any_element()
            } else {
                main.into_any_element()
            })
            .child(above)
    }
}

/// Covers the window without getting in the way of the mouse.
fn layer<T: 'static>(
    prepare: impl FnOnce(&mut Window, &mut App) -> T + 'static,
    paint: impl FnOnce(T, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        move |_, window, cx| prepare(window, cx),
        move |_, prepared, window, cx| paint(prepared, window, cx),
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The picture as large as it fits, on a plain background.
fn paint_preview(
    bounds: Bounds<Pixels>,
    picture: Option<std::sync::Arc<RenderImage>>,
    window: &mut Window,
    cx: &mut App,
) {
    let corners = Corners::all(window.rem_size() * 0.5);
    window.paint_quad(fill(bounds, cx.theme().muted).corner_radii(corners));
    let Some(picture) = picture else { return };
    let fitted = ObjectFit::Contain.get_bounds(bounds, picture.size(0));
    if let Err(error) = window.paint_image(bounds, fitted, Corners::default(), picture, 0, false) {
        editor::fault("cannot show a preview picture", error);
    }
}
