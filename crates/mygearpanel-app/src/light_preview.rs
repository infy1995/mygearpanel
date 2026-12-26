//! The moving lights on the drawing of a keyboard.
//!
//! The pictures come from the engine that lights the keyboard
//! ([`crate::effects`]), at the time of the page: nothing is asked of the
//! keyboard and it tells nothing.

use std::time::Duration;

use mygearpanel_core::{KeyboardLayout, LightFrame, PartKind};
use mygearpanel_ui::widget::MapLights;

use crate::effects::{LightEffect, Press, Scene};
use crate::keyboard_page::ui_color;

/// The time of the first picture: at the start most effects show little.
const PREVIEW_START: Duration = Duration::from_millis(1500);

/// The time from one sample press to the next.
const SAMPLE_PRESS: Duration = Duration::from_millis(700);

/// How many presses before the last one are kept: the slowest ring takes two
/// seconds to fade.
const SAMPLE_PRESSES: u128 = 3;

/// How many keys further each sample press is, so they lie all over the
/// keyboard. It shares no divisor with the number of keys of a keyboard.
const SAMPLE_STEP: usize = 37;

/// Returns what the lights of a keyboard with `layout` show with `effect` over
/// the colors `own`, for the drawing: the pictures of the same engine that
/// lights the keyboard. The drawing is not told which keys are pressed, so
/// effects that follow them show sample presses.
pub(crate) fn preview(
    layout: &'static KeyboardLayout,
    effect: LightEffect,
    includes_all: bool,
    own: LightFrame,
) -> impl Fn(Duration) -> MapLights {
    let scene = Scene {
        layout,
        effect,
        includes_all,
    };
    move |time| {
        // The start of most effects shows little.
        let time = time + PREVIEW_START;
        let presses = if effect.kind.follows_keys() {
            sample_presses(layout, time)
        } else {
            Vec::new()
        };
        let picture = scene.picture(&own, time, &presses);
        let since_press = time.as_millis() % SAMPLE_PRESS.as_millis();
        let next_press = u64::try_from(since_press)
            .ok()
            .filter(|_| effect.kind.follows_keys())
            .map(|passed| SAMPLE_PRESS.saturating_sub(Duration::from_millis(passed)));
        MapLights {
            colors: layout
                .parts()
                .map(|part| ui_color(picture.frame.color(part.id)))
                .collect(),
            next_in: picture.next_in.or(next_press),
        }
    }
}

/// Returns the last presses of someone who types one key after the other, at
/// `time`. Always the same keys: nothing here comes from the keyboard.
fn sample_presses(layout: &'static KeyboardLayout, time: Duration) -> Vec<Press> {
    let keys: Vec<_> = layout
        .parts()
        .filter(|part| part.kind == PartKind::Key && !layout.is_silent(part.id))
        .collect();
    let last = time.as_millis() / SAMPLE_PRESS.as_millis();
    (last.saturating_sub(SAMPLE_PRESSES)..=last)
        .filter_map(|press| {
            let press = usize::try_from(press).ok()?;
            let part = keys.get((press * SAMPLE_STEP) % keys.len().max(1))?;
            let at = SAMPLE_PRESS * u32::try_from(press).ok()?;
            Some(Press { part: part.id, at })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::RgbColor;
    use mygearpanel_devices::K100_LAYOUT;

    use super::*;
    use crate::effects::EffectKind;

    fn lights(effect: &str) -> impl Fn(Duration) -> MapLights {
        let own = LightFrame::filled(RgbColor::new(0, 0xCC, 0xFF));
        preview(&K100_LAYOUT, effect.parse().unwrap(), false, own)
    }

    #[test]
    fn preview_shows_the_pictures_of_the_engine() {
        let effect: LightEffect = "wave rainbow right 2".parse().unwrap();
        let own = LightFrame::filled(RgbColor::new(0, 0xCC, 0xFF));
        let scene = Scene {
            layout: &K100_LAYOUT,
            effect,
            includes_all: false,
        };
        let time = Duration::from_millis(400);

        let shown = lights("wave rainbow right 2")(time);

        let picture = scene.picture(&own, time + PREVIEW_START, &[]);
        assert_eq!(shown.next_in, picture.next_in);
        for (part, color) in K100_LAYOUT.parts().zip(&shown.colors) {
            assert_eq!(*color, ui_color(picture.frame.color(part.id)));
        }
    }

    #[test]
    fn preview_of_effects_that_follow_keys_presses_sample_keys_again_and_again() {
        for kind in ["glow 3", "ripple 3"] {
            let lights = lights(kind);
            let still = ui_color(RgbColor::new(0, 0xCC, 0xFF));
            let mut time = Duration::ZERO;
            let mut lit = 0;
            while time < Duration::from_secs(10) {
                let picture = lights(time);
                lit += usize::from(picture.colors.iter().any(|&color| color != still));
                let next = picture.next_in.expect("another key is pressed");
                assert!(next >= Duration::from_millis(50) || next <= SAMPLE_PRESS);
                time += next.max(Duration::from_millis(50));
            }
            assert!(lit > 50, "{kind} was lit {lit} times");
        }
    }

    #[test]
    fn preview_has_at_most_20_pictures_a_second() {
        for kind in EffectKind::ALL {
            let effect = LightEffect {
                kind,
                speed: crate::effects::Speed::Fast,
                ..LightEffect::default()
            };
            let own = LightFrame::filled(RgbColor::new(9, 9, 9));
            let picture = preview(&K100_LAYOUT, effect, true, own)(Duration::ZERO);

            assert!(
                picture
                    .next_in
                    .is_none_or(|next| next >= Duration::from_millis(50))
            );
            assert_eq!(picture.next_in.is_none(), kind == EffectKind::Static);
        }
    }

    #[test]
    fn sample_presses_go_over_many_keys() {
        let parts: std::collections::BTreeSet<_> = (0..200_u32)
            .flat_map(|press| sample_presses(&K100_LAYOUT, SAMPLE_PRESS * press))
            .map(|press| press.part)
            .collect();

        assert!(parts.len() > 100, "{}", parts.len());
    }
}
