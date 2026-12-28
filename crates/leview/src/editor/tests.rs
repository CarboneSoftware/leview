//! Which drawings begin and which ones stop.

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};
use leview_core::formats::FormatId;

use super::*;
use crate::ui::testing::show;
use crate::viewer::image::testing::{FakeSource, Shared, pixels};

const PICTURE: Size = [1600, 1000];

/// An editor with its pixels, zoomed in so that a part of the picture is out of the stage, and at rest.
fn zoomed(cx: &mut TestAppContext) -> (Entity<ImageEditor>, &mut VisualTestContext) {
    let images = Shared::default();
    images.lock().unwrap().picture_size = Some(PICTURE);
    let [width, height] = PICTURE;
    let info = ImageInfo {
        format: FormatId::Png,
        width,
        height,
        bit_depth: 8,
        pixel_bits: 32,
        has_alpha: false,
        pages: 1,
        animated: false,
        unseen: Vec::new(),
        attached: Vec::new(),
        density: None,
        rendered: PICTURE,
    };
    let (editor, cx) = show(cx, |window, cx| {
        let start = Start {
            name: "a.png".into(),
            info,
            images: Arc::new(FakeSource(images)),
            pixels: to_image(pixels(PICTURE)),
            drawing: Drawing::whole(PICTURE, PICTURE),
            notice: cx.new(|_| FileNotice::default()),
        };
        ImageEditor::new(start, window, cx)
    });
    editor.update(cx, |editor, cx| {
        editor.act(|session| session.choose(Tool::Rotate), cx);
        editor.zoom_by_steps(8, cx);
    });
    rest(cx);
    editor.read_with(cx, |editor, _| {
        assert!(editor.viewport.is_cut() && editor.running.is_none());
        assert!(editor.detail.is_some());
    });
    (editor, cx)
}

fn rest(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(REST * 2);
    cx.run_until_parked();
}

/// What is in progress, and whether it was told to stop.
fn running(editor: &ImageEditor) -> (Kind, bool) {
    let running = editor.running.as_ref().unwrap();
    (running.want.kind, running.stop.load(Ordering::Relaxed))
}

/// While the picture is dragged, each drawing ends, and so its detail is seen before the pointer rests.
#[gpui::test]
fn moving_the_picture_stops_no_drawing_of_what_is_seen(cx: &mut TestAppContext) {
    let (editor, cx) = zoomed(cx);
    // Nothing runs in the background until all of this ends.
    editor.update_in(cx, |editor, window, cx| {
        editor.zoom_by_steps(1, cx);
        editor.follow(window, cx);
        assert_eq!(running(editor), (Kind::Seen, false));
        for _ in 0..3 {
            editor.pan([1.0, 0.0], cx);
            editor.follow(window, cx);
            assert_eq!(running(editor), (Kind::Seen, false));
        }
        // With another picture, nobody needs it.
        editor.act(|session| session.set_tilt(30), cx);
        editor.follow(window, cx);
        assert_eq!(running(editor), (Kind::Seen, true));
    });
    rest(cx);

    editor.update_in(cx, |editor, window, cx| {
        // Near the edge of what is drawn, but not out of it.
        while editor.running.is_none() {
            assert!(editor.viewport.pan([-20.0, 0.0]) || editor.viewport.pan([0.0, -20.0]));
            editor.follow(window, cx);
        }
        assert_eq!(running(editor), (Kind::Spare, false));
        editor.viewport.pan([-1.0, -1.0]);
        editor.follow(window, cx);
        assert_eq!(running(editor), (Kind::Spare, false));
        // What is seen comes first.
        editor.zoom_by_steps(1, cx);
        editor.follow(window, cx);
        assert_eq!(running(editor), (Kind::Spare, true));
    });
}

#[gpui::test]
fn nothing_soft_stays_over_the_whole_picture(cx: &mut TestAppContext) {
    let (editor, cx) = zoomed(cx);
    for tilt in [30, 0] {
        editor.update(cx, |editor, cx| {
            editor.act(|session| session.set_tilt(tilt), cx);
        });
        cx.run_until_parked();
    }
    editor.update(cx, |editor, cx| {
        assert!(editor.detail.as_ref().unwrap().is_rough);
        editor.zoom(Viewport::show_whole, cx);
    });
    rest(cx);
    editor.read_with(cx, |editor, _| {
        assert!(editor.detail.is_none());
        assert!(!editor.base.as_ref().unwrap().is_rough);
    });
}

/// P13/AC-4: under a stroke in progress, the picture is already drawn, so only the stroke is, and with all care.
#[gpui::test]
fn a_stroke_in_progress_draws_nothing_else_again(cx: &mut TestAppContext) {
    let (editor, cx) = zoomed(cx);
    editor.update(cx, |editor, cx| editor.choose(Tool::Draw, cx));
    rest(cx);
    let mut stroke = 0;
    for step in 0..4_u8 {
        editor.update_in(cx, |editor, window, cx| {
            editor.act(
                |session| {
                    let at = [800.0 + f64::from(step) * 9.0, 500.0];
                    if step == 0 {
                        stroke = session.begin_stroke(at);
                    }
                    session.draw_to(stroke, at, 1.0, false);
                },
                cx,
            );
            editor.follow(window, cx);
            let want = &editor.running.as_ref().unwrap().want;
            assert_eq!((want.kind, want.is_rough), (Kind::Quick, false));
        });
        cx.run_until_parked();
        editor.read_with(cx, |editor, _| {
            // What is on screen is how the image is now.
            assert_eq!(editor.detail.as_ref().unwrap().look, editor.session.shown());
        });
    }
    rest(cx);
    editor.read_with(cx, |editor, _| {
        // Afterwards only what is around it, and the picture under it, are left to do.
        assert!(!editor.detail.as_ref().unwrap().is_rough);
        assert_eq!(editor.base.as_ref().unwrap().look, editor.session.shown());
        assert!(editor.running.is_none());
    });
}

/// Also if the last movement does not arrive.
#[gpui::test]
fn the_picture_goes_where_the_button_goes_up(cx: &mut TestAppContext) {
    let (editor, cx) = zoomed(cx);
    let (middle, scale) = editor.update_in(cx, |editor, window, _| {
        (editor.place.center(), f64::from(window.scale_factor()))
    });
    let corner = |cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, _| editor.viewport.on_stage([0.0; 2]))
    };
    let before = corner(cx);
    let to = middle + point(px(-60.0), px(-40.0));
    cx.simulate_mouse_down(middle, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    let after = corner(cx);
    assert!(
        (after[0] - before[0] + 60.0 * scale).abs() < 1.0,
        "{before:?} {after:?}"
    );
    assert!(
        (after[1] - before[1] + 40.0 * scale).abs() < 1.0,
        "{before:?} {after:?}"
    );
}

/// Parts of what is on screen that have to be hidden until they are drawn again.
fn covers(editor: &ImageEditor) -> usize {
    let layers = [&editor.base, &editor.detail].into_iter().flatten();
    layers
        .map(|layer| editor.covers(layer, &editor.viewport).len())
        .sum()
}

/// Nobody reads what is hidden while the drawing with its blocks is on its way, also in the parts that are not seen yet.
#[gpui::test]
fn what_is_hidden_is_covered_until_it_is_drawn(cx: &mut TestAppContext) {
    let (editor, cx) = zoomed(cx);
    let mut id = 0;
    editor.update(cx, |editor, cx| {
        editor.act(|session| session.choose(Tool::Pixelate), cx);
        editor.act(
            |session| {
                id = session.begin_area([500.0, 300.0]);
                session.draw_to(id, [900.0, 700.0], 1.0, false);
                session.settle();
            },
            cx,
        );
        assert!(covers(editor) > 0);
    });
    rest(cx);
    editor.update(cx, |editor, cx| {
        assert_eq!(covers(editor), 0);
        assert!(
            editor
                .detail
                .iter()
                .chain(&editor.base)
                .all(|layer| !layer.is_rough)
        );
        let start = editor.session.object(id).cloned().unwrap();
        editor.act(|session| session.move_object(&start, [30.0, 0.0]), cx);
        // Only what it did not hide before.
        assert!(covers(editor) > 0);
        editor.act(|session| session.move_object(&start, [0.0, 0.0]), cx);
        assert_eq!(covers(editor), 0);
        // Another picture below is another drawing, and the old one hides the same.
        editor.act(|session| session.turn(|geometry| geometry.turn(1)), cx);
        assert_eq!(covers(editor), 0);
        editor.act(|session| session.move_object(&start, [0.0, 30.0]), cx);
    });
    rest(cx);
    editor.read_with(cx, |editor, _| assert_eq!(covers(editor), 0));
}
