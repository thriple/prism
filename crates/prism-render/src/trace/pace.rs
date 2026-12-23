//! How coarse the picture is while things move (brief 69 part 5e): coarse
//! enough for about 30 pictures a second, and no coarser. The caller says
//! how long each frame took.

/// How many screen pixels each way one traced pixel covers.
const STEPS: [u32; 6] = [1, 2, 3, 4, 6, 8];
/// A frame longer than this is slow, one shorter than that has time left.
const SLOW: f64 = 1.0 / 25.0;
const FAST: f64 = 1.0 / 40.0;
/// Frames in a row before it changes.
const SLOW_FRAMES: u32 = 2;
const FAST_FRAMES: u32 = 4;
/// A step that was too slow is not tried again for this long (seconds of
/// moving), or the picture would keep changing between the two.
const BARRED: f64 = 10.0;

#[derive(Debug)]
pub struct Pacer {
    step: usize,
    slow: u32,
    fast: u32,
    clock: f64,
    /// The step that was too slow, and until when.
    barred: Option<(usize, f64)>,
}

impl Default for Pacer {
    fn default() -> Self {
        Pacer {
            step: 3,
            slow: 0,
            fast: 0,
            clock: 0.0,
            barred: None,
        }
    }
}

impl Pacer {
    pub fn divide(&self) -> u32 {
        STEPS[self.step]
    }

    /// The last frame while moving took `dt` seconds.
    pub fn frame(&mut self, dt: f64) {
        self.clock += dt;
        self.slow = if dt > SLOW { self.slow + 1 } else { 0 };
        self.fast = if dt < FAST { self.fast + 1 } else { 0 };
        if self.slow >= SLOW_FRAMES && self.step + 1 < STEPS.len() {
            self.barred = Some((self.step, self.clock + BARRED));
            self.step += 1;
            self.slow = 0;
        } else if self.fast >= FAST_FRAMES && self.step > 0 {
            let finer = self.step - 1;
            if self
                .barred
                .is_none_or(|(s, until)| s != finer || self.clock > until)
            {
                self.step = finer;
            }
            self.fast = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a GPU that needs `full` seconds for the whole picture, it settles
    /// on the finest step that keeps up, and stays there.
    #[test]
    fn it_settles_on_what_keeps_up() {
        for (full, want) in [(0.01, 1), (0.1, 2), (0.3, 3), (0.5, 4), (9.0, 8)] {
            let mut p = Pacer::default();
            let took = |p: &Pacer| {
                let d = f64::from(p.divide());
                // No frame is shorter than the screen's.
                (full / (d * d)).max(1.0 / 60.0)
            };
            for _ in 0..60 {
                p.frame(took(&p));
            }
            let mut changes = 0;
            for _ in 0..100 {
                let was = p.divide();
                p.frame(took(&p));
                changes += u32::from(p.divide() != was);
            }
            assert_eq!((p.divide(), changes), (want, 0), "{full}");
        }
    }
}
