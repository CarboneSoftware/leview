//! Which drawings begin and which ones stop.

use gpui::{Entity, TestAppContext, VisualTestContext};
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
