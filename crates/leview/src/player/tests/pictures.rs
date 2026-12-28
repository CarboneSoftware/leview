//! The small picture over the timeline (FR-24).

use super::*;
use crate::workers::Whole;

/// What the worker is asked for with the scale of the window of the tests.
fn asked(ms: u64) -> MediaCommand {
    MediaCommand::Preview {
        ms,
        size: [384, 216],
        section: 0,
    }
}

impl Video {
    fn point_at(&mut self, part: f32) {
        let rail = self.cx.debug_bounds("timeline").unwrap();
        let to = point(rail.left() + rail.size.width * part, rail.center().y);
        self.cx.simulate_mouse_move(to, None, Modifiers::default());
        self.cx.run_until_parked();
    }

    fn point_away(&mut self) {
        let to = point(px(500.0), px(300.0));
        self.cx.simulate_mouse_move(to, None, Modifiers::default());
        self.cx.run_until_parked();
    }

    /// The worker has drawn the picture of that point.
    fn draw(&mut self, ms: u64, size: [u32; 2]) {
        let bytes = vec![255; (size[0] * size[1] * 4) as usize];
        self.say(News::Preview(ms, Some(Whole { size, bytes })));
    }
}

/// FR-24/AC-1 and AC-2.
#[gpui::test]
fn the_time_is_there_at_once_and_the_picture_when_it_is_ready(cx: &mut TestAppContext) {
    let mut video = playing(cx);
    assert_eq!(video.told(), [], "nobody has looked");
    video.point_at(0.5);
    assert_eq!(video.told(), [asked(5 * MINUTE)]);
    assert!(video.sees("slider-label") && !video.sees("timeline-picture"));
    let pending = video.cx.debug_bounds("slider-label").unwrap();

    video.draw(5 * MINUTE, [384, 216]);
    assert_announced(&mut video.cx, "Image", "Picture of this moment");
    let [label, picture, bar] = ["slider-label", "timeline-picture", "player-bar"]
        .map(|id| video.cx.debug_bounds(id).unwrap());
    assert_eq!(picture.size, size(px(192.0), px(108.0)));
    assert!(label.top() <= picture.top() && picture.bottom() < label.bottom());
    assert_eq!(label.bottom(), pending.bottom());
    assert!(label.bottom() < bar.top());

    // One that stands is as high as it can be.
    video.draw(5 * MINUTE, [122, 216]);
    let picture = video.cx.debug_bounds("timeline-picture").unwrap();
    assert_eq!(picture.size, size(px(61.0), px(108.0)));

    // The same point again is not another request.
    video.cx.update(|window, _| window.refresh());
    video.event(MediaEvent::Time { ms: 9_000 });
    assert_eq!(video.told(), []);
}

#[gpui::test]
fn a_picture_of_another_point_does_not_stay(cx: &mut TestAppContext) {
    let mut video = playing(cx);
    video.point_at(0.5);
    video.draw(5 * MINUTE, [384, 216]);
    video.point_at(0.25);
    assert_eq!(video.told(), [asked(5 * MINUTE), asked(150_000)]);
    // It does not blink if the next one comes soon.
    video.wait(200);
    assert!(video.sees("timeline-picture"));
    video.draw(150_000, [384, 216]);
    video.wait(1_000);
    assert!(video.sees("timeline-picture"));

    video.point_at(0.75);
    video.wait(300);
    assert!(video.sees("slider-label") && !video.sees("timeline-picture"));
    // There is none, and the time is enough.
    video.say(News::Preview(450_000, None));
    assert!(video.sees("slider-label") && !video.sees("timeline-picture"));
}

#[gpui::test]
fn nothing_goes_on_when_the_pointer_leaves(cx: &mut TestAppContext) {
    let mut video = playing(cx);
    video.point_at(0.5);
    video.draw(5 * MINUTE, [384, 216]);
    video.told();
    video.point_away();
    assert_eq!(video.told(), [MediaCommand::PreviewEnd]);
    assert!(!video.sees("timeline-picture"));
    // What was on its way comes too late.
    video.draw(5 * MINUTE, [384, 216]);
    video.point_away();
    assert_eq!(video.told(), []);

    // The one of the last time is not seen again.
    video.point_at(0.25);
    assert_eq!(video.told(), [asked(150_000)]);
    assert!(!video.sees("timeline-picture"));
    video.draw(150_000, [384, 216]);
    video.wait(3_100);
    assert!(video.is_hidden());
    assert_eq!(video.told(), [MediaCommand::PreviewEnd]);
    assert!(!video.sees("timeline-picture"));
}

/// What is on screen is already the picture of that point.
#[gpui::test]
fn while_the_timeline_is_dragged_there_is_only_the_time(cx: &mut TestAppContext) {
    let mut video = playing(cx);
    video.point_at(0.5);
    video.draw(5 * MINUTE, [384, 216]);
    video.told();
    let rail = video.cx.debug_bounds("timeline").unwrap();
    let at = |part: f32| point(rail.left() + rail.size.width * part, rail.center().y);
    let (left, none) = (MouseButton::Left, Modifiers::default());
    video.cx.simulate_mouse_down(at(0.5), left, none);
    video.cx.simulate_mouse_move(at(0.25), left, none);
    let seek = |ms| MediaCommand::Seek { ms, exact: false };
    assert_eq!(
        video.told(),
        [MediaCommand::PreviewEnd, seek(5 * MINUTE), seek(150_000)]
    );
    assert!(video.sees("slider-label") && !video.sees("timeline-picture"));
    video.cx.simulate_mouse_up(at(0.25), left, none);
    video.told();
    video.point_at(0.75);
    assert_eq!(video.told(), [asked(450_000)]);
}
