//! Everything that moves goes through here, so it all moves alike and can all be turned off at once.
//! Nothing asks for another frame once it has arrived.

use super::platform;
use eframe::egui::{Context, Id, Rect, Ui, UiBuilder, pos2, vec2};
use std::cell::Cell;

/// For what's small or close by, and for whole pages.
pub const QUICK: f32 = 0.14;
pub const SMOOTH: f32 = 0.22;

#[derive(Clone, Copy)]
struct Trip {
    from: f32,
    to: f32,
    since: f64,
    /// How many seconds it takes.
    long: f32,
}

thread_local! {
    /// Everything's drawn on one thread.
    static CALM: Cell<bool> = const { Cell::new(false) };
}

/// Asked whenever the window opens: `still` is the setting here, and Windows has one of its own.
pub fn settle(still: bool) {
    CALM.set(still || platform::wants_calm());
    platform::popup_motion(still);
}

/// Whether things should be where they belong at once.
pub fn calm() -> bool {
    CALM.get()
}

/// Fast at first, then settling.
pub fn ease(at: f32) -> f32 {
    1.0 - (1.0 - at.clamp(0.0, 1.0)).powi(3)
}

/// Goes from 0 to 1 when `on` turns true, and back. Turned round on the way, it goes on from where it is.
pub fn turn(ctx: &Context, id: Id, on: bool, seconds: f32) -> f32 {
    follow(ctx, id, f32::from(u8::from(on)), seconds)
}

/// Follows a number that changes now and then, such as where a highlight belongs. The first time it's there at once.
pub fn follow(ctx: &Context, id: Id, to: f32, seconds: f32) -> f32 {
    let seconds = if calm() { 0.0 } else { seconds };
    let now = ctx.input(|i| i.time);
    let mut trip = ctx.data(|d| d.get_temp::<Trip>(id)).unwrap_or(Trip { from: to, to, since: f64::NEG_INFINITY, long: 0.0 });
    let place = |trip: Trip| {
        let gone = if trip.long > 0.0 { ((now - trip.since) as f32 / trip.long).min(1.0) } else { 1.0 };
        if gone < 1.0 { (trip.from + (trip.to - trip.from) * ease(gone), true) } else { (trip.to, false) }
    };
    if trip.to != to {
        trip = Trip { from: place(trip).0, to, since: now, long: seconds };
    }
    let (here, moving) = place(trip);
    ctx.data_mut(|d| d.insert_temp(id, trip));
    if moving {
        ctx.request_repaint();
    }
    here
}

/// Puts what `follow` follows somewhere at once, to set off from there. A page slides in from the side like that.
pub fn put(ctx: &Context, id: Id, at: f32) {
    ctx.data_mut(|d| d.insert_temp(id, Trip { from: at, to: at, since: f64::NEG_INFINITY, long: 0.0 }));
}

/// Sets off something that runs its course once. Its time starts when it's first drawn, however long this frame takes.
pub fn begin(ctx: &Context, id: Id) {
    ctx.data_mut(|d| d.insert_temp(id, f64::NAN));
    ctx.request_repaint();
}

/// How many seconds that has been going, until `long` have gone by.
pub fn run(ctx: &Context, id: Id, long: f32) -> Option<f32> {
    let since = ctx.data(|d| d.get_temp::<f64>(id))?;
    let now = ctx.input(|i| i.time);
    let since = if since.is_nan() { now } else { since };
    let gone = (now - since) as f32;
    if calm() || gone >= long {
        ctx.data_mut(|d| d.remove::<f64>(id));
        return None;
    }
    ctx.data_mut(|d| d.insert_temp(id, since));
    ctx.request_repaint();
    Some(gone)
}

/// The nearest whole pixel, so that what's written and what's around it move as one.
pub fn near(ctx: &Context, at: f32) -> f32 {
    let scale = ctx.pixels_per_point();
    (at * scale).round() / scale
}

/// Something that comes and goes: it opens up downwards, and whatever is under it makes room. Nothing while it's gone.
pub fn appear<R>(ui: &mut Ui, id: Id, on: bool, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let open = turn(ui.ctx(), id, on, SMOOTH);
    // Whatever comes after it is the same thing to egui whether this is there or not.
    if open <= 0.0 {
        ui.skip_ahead_auto_ids(1);
        return None;
    }
    if open >= 1.0 {
        let inside = ui.scope_builder(UiBuilder::new().id_salt(id), add);
        ui.ctx().data_mut(|d| d.insert_temp(id, inside.response.rect.height()));
        return Some(inside.inner);
    }
    // How tall it is was seen the last time. If there wasn't one, it's known as soon as it has been laid out.
    let start = ui.cursor().min;
    let tall = ui.ctx().data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
    let spot = Rect::from_min_size(start, vec2(ui.available_width(), ui.available_height().max(tall)));
    let mut inside = ui.new_child(UiBuilder::new().max_rect(spot).id_salt(id));
    let seen = Rect::from_min_max(pos2(f32::NEG_INFINITY, start.y), pos2(f32::INFINITY, near(ui.ctx(), start.y + tall * open)));
    inside.set_clip_rect(seen.intersect(ui.clip_rect()));
    inside.multiply_opacity(open);
    let answer = add(&mut inside);
    let tall = inside.min_rect().height();
    ui.ctx().data_mut(|d| d.insert_temp(id, tall));
    ui.advance_cursor_after_rect(Rect::from_min_size(start, vec2(spot.width(), near(ui.ctx(), tall * open))));
    Some(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{RawInput, Rect, Vec2};

    /// One frame at this time, and what came of it.
    fn at<T: Default>(ctx: &Context, time: f64, what: impl Fn(&Context) -> T) -> T {
        let mut out = T::default();
        let screen = Rect::from_min_size(Default::default(), Vec2::splat(100.0));
        ctx.run_ui(RawInput { time: Some(time), screen_rect: Some(screen), ..Default::default() }, |ui| out = what(ui.ctx())).textures_delta.clear();
        out
    }

    #[test]
    fn turned_round_on_the_way_it_goes_on_from_where_it_is() {
        let (ctx, id) = (Context::default(), Id::unique("made up"));
        let look = |time, on| at(&ctx, time, |ctx| turn(ctx, id, on, 0.2));
        assert_eq!(look(1.0, false), 0.0);
        let mut before = 0.0;
        // On for half the time, off for a while, and on again.
        for step in 1..60 {
            let here = look(1.0 + f64::from(step) * 0.01, !(12..18).contains(&step));
            // Nothing goes faster than right at the start, three times as fast as on average.
            assert!((here - before).abs() < 0.16, "from {before} to {here} at step {step}");
            before = here;
        }
        assert_eq!(before, 1.0);
    }

    #[test]
    fn asked_for_at_another_speed_on_the_way_it_does_not_go_back() {
        let (ctx, id) = (Context::default(), Id::unique("made up"));
        let look = |time, to, seconds| at(&ctx, time, |ctx| follow(ctx, id, to, seconds));
        assert_eq!((look(1.0, 0.0, QUICK), look(1.01, 10.0, QUICK)), (0.0, 0.0));
        let quick = look(1.10, 10.0, QUICK);
        let then = look(1.11, 10.0, SMOOTH);
        assert!(then > quick, "from {quick} back to {then}");
        assert_eq!(look(1.40, 10.0, SMOOTH), 10.0);
    }
}
