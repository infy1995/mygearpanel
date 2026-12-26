//! Counts for the tests how often lights flash.

use mygearpanel_core::RgbColor;

/// A light turns when it changes by more than half of the way from dark to
/// bright.
pub(super) const HALF: u8 = 128;
/// The same for a quarter, which is easy to see on a single key.
pub(super) const QUARTER: u8 = 64;

/// One of the three colors of a light.
#[derive(Clone, Default)]
struct Channel {
    /// The last extreme, and whether it was bright.
    extreme: Option<(u8, bool)>,
    /// When it turned, in milliseconds.
    turns: Vec<u64>,
}

/// Lights that are watched for a while.
///
/// A flash is two turns of one of the three colors of a light: down by more
/// than a limit from its last peak, and up by as much from the lowest point
/// after it, or the other way round.
pub(super) struct Watch {
    limit: u8,
    lights: Vec<[Channel; 3]>,
}

impl Watch {
    /// Starts to watch lights that turn when they change by more than `limit`.
    pub(super) const fn new(limit: u8) -> Self {
        Self {
            limit,
            lights: Vec::new(),
        }
    }

    /// Looks at the lights, always the same ones in the same order.
    pub(super) fn look(&mut self, millis: u64, colors: impl Iterator<Item = RgbColor>) {
        for (at, color) in colors.enumerate() {
            if self.lights.len() == at {
                self.lights.push(Default::default());
            }
            let levels = [color.r, color.g, color.b];
            for (level, channel) in levels.into_iter().zip(&mut self.lights[at]) {
                let (extreme, is_up) = channel.extreme.get_or_insert((level, true));
                if (level > *extreme) == *is_up {
                    *extreme = level;
                } else if level.abs_diff(*extreme) > self.limit {
                    *extreme = level;
                    *is_up = !*is_up;
                    channel.turns.push(millis);
                }
            }
        }
    }

    /// Returns the most times that one light flashed within one second.
    pub(super) fn most(&self) -> usize {
        let flashes = self.lights.iter().flatten().map(|channel| {
            let within = |from: &u64| {
                let window = *from..*from + 1000;
                let turns = channel.turns.iter();
                turns.filter(|at| window.contains(at)).count()
            };
            channel.turns.iter().map(within).max().unwrap_or(0) / 2
        });
        flashes.max().unwrap_or(0)
    }
}
