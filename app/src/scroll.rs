//! Mouse wheels send line steps. Trackpads already supply pixel motion and inertia.
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Steps {
    pixels: f32,
    last: Option<Instant>,
}

impl Steps {
    pub fn take(&mut self, dy: f32, precise: bool, start: bool, now: Instant) -> isize {
        if !precise {
            *self = Self::default();
            return if dy == 0. { 0 } else { dy.signum() as isize };
        }
        if start
            || self
                .last
                .is_some_and(|t| now.duration_since(t) > Duration::from_millis(180))
            || dy * self.pixels < 0.
        {
            self.pixels = 0.;
        }
        self.last = Some(now);
        self.pixels += dy;
        // Roughly the height of one exposed tab.
        let steps = (self.pixels / 44.).trunc();
        self.pixels -= steps * 44.;
        steps as isize
    }
}

pub struct Glide {
    target: f32,
    last: Instant,
}

impl Glide {
    pub fn wheel(
        current: f32,
        pending: Option<&Self>,
        delta: f32,
        limit: f32,
        now: Instant,
    ) -> Self {
        let base = pending
            .filter(|s| (s.target - current) * delta > 0.)
            .map_or(current, |s| s.target);
        Self {
            target: (base + delta).clamp(-limit, 0.),
            last: pending.map_or(now, |s| s.last),
        }
    }

    pub fn frame(&mut self, current: f32, limit: f32, now: Instant) -> (f32, bool) {
        self.target = self.target.clamp(-limit, 0.);
        let dt = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        let remaining = (self.target - current) * (-32. * dt).exp();
        if remaining.abs() < 0.4 {
            (self.target, true)
        } else {
            (self.target - remaining, false)
        }
    }
}

pub fn reveal_offset(offset: f32, height: f32, top: f32, line: f32) -> f32 {
    let margin = 40_f32.min(((height - line) * 0.5).max(0.));
    let y = top + offset;
    if y < margin {
        (margin - top).min(0.)
    } else if y + line > height - margin {
        (height - margin - line - top).min(0.)
    } else {
        offset
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trackpad_accumulates_and_reverses_without_carry() {
        let mut s = Steps::default();
        let t = Instant::now();
        for _ in 0..43 {
            assert_eq!(s.take(1., true, false, t), 0);
        }
        assert_eq!(s.take(2., true, false, t), 1);
        assert_eq!(s.take(-44., true, false, t), -1);
        assert_eq!(s.take(30., true, false, t), 0);
        assert_eq!(s.take(30., true, true, t), 0);
        assert_eq!(s.take(30., true, false, t + Duration::from_secs(1)), 0);
        assert_eq!(s.take(-20., false, false, t), -1);
    }

    #[test]
    fn wheel_is_time_based_and_interruptible() {
        let t = Instant::now();
        let mut g = Glide::wheel(0., None, -80., 100., t);
        let mid = g.frame(0., 100., t + Duration::from_millis(10)).0;
        let end = g.frame(mid, 100., t + Duration::from_millis(20)).0;
        let once = Glide::wheel(0., None, -80., 100., t)
            .frame(0., 100., t + Duration::from_millis(20))
            .0;
        assert!((end - once).abs() < 0.001);
        assert_eq!(Glide::wheel(end, Some(&g), -80., 100., t).target, -100.);
        assert_eq!(Glide::wheel(end, Some(&g), 10., 100., t).target, end + 10.);
        assert_eq!(g.frame(end, 30., t + Duration::from_secs(1)), (-30., true));
    }

    #[test]
    fn reveal_includes_top_padding_and_stays_still_once_visible() {
        let top = 435. + 35.5;
        let offset = reveal_offset(0., 480., top, 23.);
        assert_eq!(offset + top + 23., 440.);
        assert_eq!(reveal_offset(offset, 480., top, 23.), offset);
        assert_eq!(reveal_offset(-500., 480., 35.5, 27.), 0.);
    }
}
