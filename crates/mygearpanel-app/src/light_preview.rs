//! The moving lights on the drawing of a keyboard.
//!
//! The pictures come from the engine that lights the keyboard
//! ([`crate::effects`]), at the time of the page: nothing is asked of the
//! keyboard and it tells nothing. Only while an effect answers the keys that
//! the user presses or the sound of the computer, the device worker sends the
//! pictures of the keyboard instead ([`crate::effects::LightsPicture`]). Nothing
//! here listens to that sound.
//!
//! A keyboard that computes its effects itself has pictures of its own
//! ([`crate::effects::stored`]), always with sample presses.

use std::rc::Rc;
use std::time::Duration;

use mygearpanel_core::{
    KeyboardLayout, KeyboardPart, LightFrame, PartId, PartKind, Place, RgbColor, StoredEffect,
    StoredLight,
};
use mygearpanel_ui::geometry::Size;
use mygearpanel_ui::theme::Color;
use mygearpanel_ui::widget::{MapLights, Tile, TileMap};

use crate::effects::stored::StoredScene;
use crate::effects::{
    Bars, EffectKind, Elapsed, LightEffect, LightsPicture, Picture, Press, Scene, middle_of,
};
use crate::keyboard_page::{map_rect, ui_color};

/// The time of the first picture: at the start most effects show little.
const PREVIEW_START: Duration = Duration::from_millis(1500);

/// The same for a heat map, which somebody has typed on for a while.
const WARM_START: Duration = Duration::from_secs(60);

/// What the drawing types for a heat map, again and again: it needs keys that
/// are pressed often and others that are not.
const SAMPLE_TEXT: &[u8] = b"the rest of the sea sees the last stars and the east wind rises";

/// The time from one of these letters to the next, and how many of them the
/// heat map still shows.
const SAMPLE_LETTER: Duration = Duration::from_millis(250);
const SAMPLE_LETTERS: u128 = 240;

/// The time from one sample press to the next.
const SAMPLE_PRESS: Duration = Duration::from_millis(700);

/// How many presses before the last one are kept: the slowest ring matters for
/// almost five seconds.
const SAMPLE_PRESSES: u128 = 6;

/// How many keys further each sample press is, so they lie all over the
/// keyboard. It shares no divisor with the number of keys of a keyboard.
const SAMPLE_STEP: usize = 37;

/// How many moments of the time the still picture of an effect shows side by side.
const STILL_COLUMNS: u32 = 16;

/// How bright a light is at least on a still drawing: the face of a darker key looks grey, as
/// if it were off.
const STILL_LIGHT: u8 = 0xA0;

/// The pressed keys, or the sound, that an effect on the drawing answers.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Presses<'a> {
    /// Samples, so somebody who chooses an effect sees what it does.
    Samples,
    /// None: the user pressed a key or something was played, so the samples are
    /// over, but what came of it may not be shown any more.
    Over,
    /// The real ones: the keyboard shows these colors.
    Real(&'a LightsPicture),
}

/// Returns what the lights of a keyboard show with the effect of `scene` over
/// the colors `own`, for the drawing: the pictures of the same engine that
/// lights the keyboard. `cover` paints what lies over them. If it `has_samples`,
/// an effect that follows the keys shows sample presses and one that follows the
/// sound shows bars as some music might move them; else no key is pressed and
/// nothing plays.
pub(crate) fn preview(
    scene: Scene<'static>,
    own: LightFrame,
    cover: impl Fn(&mut LightFrame),
    has_samples: bool,
) -> impl Fn(Duration) -> MapLights {
    move |shown| {
        let mut picture = sample_picture(scene, &own, shown, has_samples);
        cover(&mut picture.frame);
        map_lights(scene.layout, &picture)
    }
}

/// Returns the picture of [`preview`] after it is `shown` for this time, without what lies
/// over the lights.
fn sample_picture(
    scene: Scene<'static>,
    own: &LightFrame,
    shown: Duration,
    has_samples: bool,
) -> Picture {
    let Scene { layout, effect, .. } = scene;
    let has_example = has_samples && effect.kind.follows_sound();
    let has_samples = has_samples && effect.kind.follows_keys();
    let (time, presses) = match effect.kind {
        _ if !has_samples => (shown + PREVIEW_START, Vec::new()),
        EffectKind::HeatMap => {
            let time = shown + WARM_START;
            (time, sample_typing(effect, time))
        }
        _ => {
            let time = shown + PREVIEW_START;
            (time, sample_presses(layout, effect, time))
        }
    };
    let bars = if has_example {
        Bars::example(layout, time)
    } else {
        Bars::default()
    };
    let elapsed = Elapsed {
        effect: time,
        edge: shown,
    };
    let mut picture = scene.picture_with(own, elapsed, &presses, &bars);
    picture.next_in = if has_example {
        Some(effect.frame_time())
    } else {
        let next_press = has_samples.then(|| until_next_press(time));
        picture.next_in.or(next_press)
    };
    picture
}

/// Returns the lights of `scene` standing still, for a drawing beside something else than the
/// lights: always the same moment, whatever the user presses. A light that looks off then is
/// brighter.
pub(crate) fn still_lights(scene: Scene<'static>, own: &LightFrame) -> LightFrame {
    let picture = sample_picture(scene, own, Duration::ZERO, true);
    never_dark(scene.layout, picture.frame, own)
}

/// Returns the same for the light of `scene`, which the keyboard computes itself.
pub(crate) fn still_stored_lights(scene: StoredScene<'static>) -> LightFrame {
    let own = StoredScene {
        light: StoredLight {
            is_on: true,
            effect: Some(StoredEffect::Static),
            ..scene.light
        },
        ..scene
    };
    let [picture, own] = [scene, own].map(|scene| stored_picture(scene, Duration::ZERO).frame);
    if scene.light.is_on {
        never_dark(scene.layout, picture, &own)
    } else {
        own
    }
}

/// Returns `frame` with every part of `layout` at least [`STILL_LIGHT`] bright, or as bright as
/// in `own` if that is less. Each keeps its color; one without any has that of `own`.
fn never_dark(layout: &KeyboardLayout, mut frame: LightFrame, own: &LightFrame) -> LightFrame {
    for part in layout.parts() {
        let (shown, own) = (frame.color(part.id), own.color(part.id));
        let least = STILL_LIGHT.min(brightest(own));
        if brightest(shown) >= least {
            continue;
        }
        // So near to black, what is left of its color is chance.
        let color = if brightest(shown) < 0x10 { own } else { shown };
        let brightest = u16::from(brightest(color));
        let lift = |channel| {
            let channel = u16::from(channel) * u16::from(least) / brightest;
            u8::try_from(channel).unwrap_or(least)
        };
        let color = RgbColor::new(lift(color.r), lift(color.g), lift(color.b));
        frame.set(part.id, color);
    }
    frame
}

fn brightest(color: RgbColor) -> u8 {
    color.r.max(color.g).max(color.b)
}

/// Returns the picture of `scene` that the drawing has after it is `shown` for
/// this time. An effect that follows the keys shows sample presses: nothing of
/// what the user types gets here.
pub(crate) fn stored_picture(scene: StoredScene<'static>, shown: Duration) -> Picture {
    let time = shown + PREVIEW_START;
    let effect = scene.light.effect.filter(|_| scene.light.is_on);
    if !effect.is_some_and(StoredEffect::follows_keys) {
        return scene.picture(time, &[]);
    }
    let presses: Vec<_> = sample_keys(scene.layout, time)
        .map(|(part, at)| Press::new(part, at))
        .collect();
    let picture = scene.picture(time, &presses);
    Picture {
        next_in: picture.next_in.or(Some(until_next_press(time))),
        ..picture
    }
}

/// Returns the [pictures](stored_picture) of the light of `scene`, which the
/// keyboard computes itself, for the drawing.
pub(crate) fn stored_preview(scene: StoredScene<'static>) -> impl Fn(Duration) -> MapLights {
    move |shown| map_lights(scene.layout, &stored_picture(scene, shown))
}

/// Returns the drawing of the keys of `layout` for the tiles of its effects. So small, the
/// lights around the keys could not be told apart.
pub(crate) fn tile_map(layout: &KeyboardLayout) -> TileMap {
    let is_key = |part: &&KeyboardPart| {
        let is_wheel = layout.wheel_button == Some(part.id);
        matches!(part.kind, PartKind::Key | PartKind::Fixed) && !is_wheel
    };
    let places = || layout.parts().filter(is_key).map(|part| part.place);
    let left = places().map(|place| place.x).min().unwrap_or(0);
    let top = places().map(|place| place.y).min().unwrap_or(0);
    let right = places().map(|place| place.x + place.width).max();
    let bottom = places().map(|place| place.y + place.height).max();
    let size = Size::new(
        f32::from(right.unwrap_or(1) - left),
        f32::from(bottom.unwrap_or(1) - top),
    );
    let parts = layout.parts().map(|part| {
        let place = Place {
            x: part.place.x.saturating_sub(left),
            y: part.place.y.saturating_sub(top),
            ..part.place
        };
        is_key(&part).then(|| map_rect(place))
    });
    TileMap::new(size, parts)
}

/// Returns the tile `name` of an effect that shows `lights` on `map`, the drawing of
/// `layout`: it moves while the user points at it. Where all keys have the same color at a
/// time, the still picture shows the way through `even_round` from left to right.
pub(crate) fn effect_tile<Msg>(
    (map, layout): (TileMap, &'static KeyboardLayout),
    lights: impl Fn(Duration) -> MapLights + 'static,
    even_round: Option<Duration>,
    name: &str,
) -> Tile<Msg> {
    let lights = Rc::new(lights);
    let moving = lights.clone();
    let still = move || still_picture(layout, lights.as_ref(), even_round);
    Tile::map(map, still, name).moving(move |shown| moving(shown))
}

/// Returns the colors of the still picture on an [`effect_tile`].
fn still_picture(
    layout: &KeyboardLayout,
    lights: &impl Fn(Duration) -> MapLights,
    even_round: Option<Duration>,
) -> Vec<Color> {
    match even_round {
        Some(round) => colors_through(layout, lights, round),
        None => lights(Duration::ZERO).colors,
    }
}

/// Returns the colors of the parts of `layout` when each column shows `lights` a little
/// later than the one before, all of them together for the time `round`.
fn colors_through(
    layout: &KeyboardLayout,
    lights: &impl Fn(Duration) -> MapLights,
    round: Duration,
) -> Vec<Color> {
    let columns: Vec<_> = (0..STILL_COLUMNS)
        .map(|column| lights(round * column / STILL_COLUMNS).colors)
        .collect();
    let parts = layout.parts().enumerate();
    let color = |(index, part): (usize, &KeyboardPart)| {
        let (x, _) = middle_of(part);
        let column = x * STILL_COLUMNS / u32::from(layout.size.0).max(1);
        columns.get(column as usize)?.get(index).copied()
    };
    parts.filter_map(color).collect()
}

/// Returns `picture` as lights of the drawing of `layout`.
fn map_lights(layout: &KeyboardLayout, picture: &Picture) -> MapLights {
    MapLights {
        colors: layout
            .parts()
            .map(|part| ui_color(picture.frame.color(part.id)))
            .collect(),
        next_in: picture.next_in,
    }
}

/// Returns the time from `time` to the next of the [sample keys](sample_keys).
fn until_next_press(time: Duration) -> Duration {
    let passed = time.as_millis() % SAMPLE_PRESS.as_millis();
    let passed = u64::try_from(passed).unwrap_or_default();
    SAMPLE_PRESS.saturating_sub(Duration::from_millis(passed))
}

/// Returns the last keys that someone presses who types one after the other, at
/// `time`, each with its own time. Always the same keys: nothing here comes from
/// the keyboard.
pub(crate) fn sample_keys(
    layout: &'static KeyboardLayout,
    time: Duration,
) -> impl Iterator<Item = (PartId, Duration)> {
    let keys: Vec<_> = layout
        .parts()
        .filter(|part| part.kind == PartKind::Key && !layout.is_silent(part.id))
        .collect();
    let last = time.as_millis() / SAMPLE_PRESS.as_millis();
    let presses = last.saturating_sub(SAMPLE_PRESSES)..=last;
    presses.filter_map(move |press| {
        let press = u32::try_from(press).unwrap_or(0);
        let key = (press as usize * SAMPLE_STEP) % keys.len().max(1);
        let part = keys.get(key)?;
        Some((part.id, SAMPLE_PRESS * press))
    })
}

/// Returns the [sample keys](sample_keys) as presses of `effect`.
fn sample_presses(
    layout: &'static KeyboardLayout,
    effect: LightEffect,
    time: Duration,
) -> Vec<Press> {
    let mut presses = Vec::new();
    for (part, at) in sample_keys(layout, time) {
        effect.press(&mut presses, part, at);
    }
    presses
}

/// Returns the warmth of the keys at `time` while somebody types
/// [`SAMPLE_TEXT`].
fn sample_typing(effect: LightEffect, time: Duration) -> Vec<Press> {
    let last = time.as_millis() / SAMPLE_LETTER.as_millis();
    let mut presses = Vec::new();
    for letter in last.saturating_sub(SAMPLE_LETTERS)..=last {
        let letter = u32::try_from(letter).unwrap_or(0);
        let typed = SAMPLE_TEXT[letter as usize % SAMPLE_TEXT.len()];
        effect.press(&mut presses, letter_key(typed), SAMPLE_LETTER * letter);
    }
    presses
}

/// Returns the key of a lower-case letter, or the space bar.
const fn letter_key(letter: u8) -> PartId {
    match letter {
        b'a'..=b'z' => PartId(letter - b'a' + 4),
        _ => PartId(44),
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::{Brightness, LightSpeed, StoredColor};
    use mygearpanel_devices::{ALU104_LAYOUT, K100_LAYOUT, ONIONITE_LIGHT};
    use mygearpanel_ui::Color;

    use super::*;
    use crate::effects::EdgeLight;
    use crate::indicators::{Indicator, IndicatorStates, Indicators};

    fn scene(effect: LightEffect, edge: EdgeLight) -> Scene<'static> {
        Scene {
            layout: &K100_LAYOUT,
            effect,
            edge,
        }
    }

    fn lights(effect: &str) -> impl Fn(Duration) -> MapLights {
        let own = LightFrame::filled(RgbColor::new(0, 0xCC, 0xFF));
        preview(
            scene(effect.parse().unwrap(), EdgeLight::Own),
            own,
            |_| {},
            true,
        )
    }

    #[test]
    fn preview_shows_the_pictures_of_the_engine() {
        let effect: LightEffect = "wave rainbow right 2".parse().unwrap();
        let own = LightFrame::filled(RgbColor::new(0, 0xCC, 0xFF));
        let scene = Scene {
            layout: &K100_LAYOUT,
            effect,
            edge: EdgeLight::Own,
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
        for kind in ["glow 3", "ripple 3", "sparks 3"] {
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

    fn stored(light: &str) -> StoredScene<'static> {
        StoredScene {
            layout: &ALU104_LAYOUT,
            light: light.parse().unwrap(),
        }
    }

    /// Checks that no two `pictures` of effects are alike and that each has some light.
    fn assert_differ<Kind: std::fmt::Debug>(pictures: &[(Kind, Vec<Color>)]) {
        for (at, (kind, colors)) in pictures.iter().enumerate() {
            assert!(
                colors
                    .iter()
                    .any(|color| color.r.max(color.g).max(color.b) > 130),
                "{kind:?}"
            );
            let same = pictures[..at].iter().find(|(_, other)| other == colors);
            assert!(same.is_none(), "{kind:?} and {:?}", same.map(|one| &one.0));
        }
    }

    #[test]
    fn still_pictures_differ_between_the_effects_of_a_controlled_keyboard() {
        let pictures = EffectKind::ALL.map(|kind| {
            let effect = LightEffect {
                kind,
                ..LightEffect::default()
            };
            let scene = scene(effect, EdgeLight::Own);
            let own = LightFrame::filled(RgbColor::new(0, 0xCC, 0xFF));
            let lights = preview(scene, own, |_| {}, true);
            (
                kind,
                still_picture(scene.layout, &lights, scene.even_round()),
            )
        });
        assert_differ(&pictures);
    }

    #[test]
    fn still_pictures_differ_between_the_stored_effects() {
        for color in ["00ccff", "rainbow"] {
            let pictures = StoredEffect::ALL.map(|effect| {
                let scene = stored(&format!("on {effect} 100 3 - {color}"));
                let lights = stored_preview(scene);
                (
                    effect,
                    still_picture(scene.layout, &lights, scene.even_round()),
                )
            });
            assert_differ(&pictures);
        }
    }

    #[test]
    fn small_drawing_has_the_place_of_every_part_but_shows_only_the_keys() {
        for layout in [&K100_LAYOUT, &ALU104_LAYOUT] {
            let map = tile_map(layout);
            assert_eq!(map.places().len(), layout.parts().count());
            for (part, place) in layout.parts().zip(map.places()) {
                let is_light = matches!(part.kind, PartKind::Light | PartKind::Edge);
                let is_wheel = layout.wheel_button == Some(part.id);
                assert_eq!(place.is_none(), is_light || is_wheel, "{:?}", part.id);
                let Some(place) = place else { continue };
                assert!(place.x >= 0.0 && place.right() <= map.size().width);
                assert!(place.y >= 0.0 && place.bottom() <= map.size().height);
            }
        }
    }

    #[test]
    fn stored_preview_shows_the_pictures_of_the_keyboard() {
        let scene = stored("on wave 100 3 right rainbow");
        let time = Duration::from_millis(400);

        let shown = stored_preview(scene)(time);

        let picture = scene.picture(time + PREVIEW_START, &[]);
        assert_eq!(shown.next_in, picture.next_in);
        for (part, color) in ALU104_LAYOUT.parts().zip(&shown.colors) {
            assert_eq!(*color, ui_color(picture.frame.color(part.id)));
        }
    }

    #[test]
    fn stored_preview_presses_sample_keys_again_and_again() {
        for effect in ["key_light", "key_dark", "rings", "explode", "launch"] {
            for speed in 1..=5 {
                let lights = stored_preview(stored(&format!("on {effect} 100 {speed} - 00ccff")));
                let (mut time, mut pictures) = (Duration::ZERO, Vec::new());
                while time < Duration::from_secs(10) {
                    let picture = lights(time);
                    let next = picture.next_in.expect("another key is pressed");
                    assert!(next > Duration::ZERO && next <= SAMPLE_PRESS, "{effect}");
                    time += next;
                    pictures.push((time, picture.colors));
                }
                // Something changes also in the last seconds.
                let late = pictures.iter().filter(|(at, _)| at.as_secs() >= 8);
                let mut late = late.map(|(_, colors)| colors);
                let first = late.next().unwrap();
                assert!(late.any(|colors| colors != first), "{effect} {speed}");
            }
        }
    }

    #[test]
    fn stored_preview_of_still_light_asks_for_no_other_picture() {
        for light in [
            "on static 100 3 - 00ccff",
            "off launch 100 3 - 00ccff",
            "off wave 100 3 right rainbow",
        ] {
            assert_eq!(stored_preview(stored(light))(SAMPLE_PRESS).next_in, None);
        }
    }

    #[test]
    fn preview_without_samples_stands_still_in_the_own_colors() {
        for kind in ["glow 3", "ripple 3", "sparks 3", "heat"] {
            let own = LightFrame::filled(RgbColor::new(0, 0xCC, 0xFF));
            let effect = kind.parse().unwrap();
            let lights = preview(scene(effect, EdgeLight::Own), own, |_| {}, false);

            let picture = lights(Duration::from_secs(1));

            assert_eq!(picture.next_in, None, "{kind}");
            let still = ui_color(RgbColor::new(0, 0xCC, 0xFF));
            assert!(picture.colors.iter().all(|&color| color == still), "{kind}");
        }
    }

    #[test]
    fn preview_of_the_music_plays_an_example_until_there_is_a_sound() {
        let own = LightFrame::filled(RgbColor::new(0, 0xCC, 0xFF));
        let shown = |has_samples| {
            let effect = "music".parse().unwrap();
            preview(
                scene(effect, EdgeLight::Own),
                own.clone(),
                |_| {},
                has_samples,
            )
        };

        let (example, later) = [0, 1].map(|at| shown(true)(Duration::from_secs(at))).into();
        let still = shown(false)(Duration::ZERO);

        assert_ne!(example.colors, later.colors);
        assert_eq!(example.next_in, Some(Duration::from_millis(50)));
        assert_ne!(still.colors, example.colors);
        assert_eq!(still.colors, shown(false)(Duration::from_secs(1)).colors);
        assert_eq!(still.next_in, None);
    }

    #[test]
    fn preview_shows_the_indicators_over_every_moving_effect() {
        for kind in EffectKind::ALL {
            let effect = LightEffect {
                kind,
                ..LightEffect::default()
            };
            let own = LightFrame::filled(RgbColor::new(0, 0xCC, 0xFF));
            let indicators = Indicators::default().with(Indicator::CapsLock, true);
            let states = IndicatorStates {
                caps_lock: true,
                shortcut_lock: true,
            };
            let cover = move |frame: &mut LightFrame| {
                indicators.paint(&K100_LAYOUT, states, frame);
            };
            let lights = preview(scene(effect, EdgeLight::LikeKeys), own, cover, true);

            for time in [0, 700, 5000] {
                let colors = lights(Duration::from_millis(time)).colors;
                for indicator in Indicator::ALL {
                    let part = indicator.part(&K100_LAYOUT);
                    let at = K100_LAYOUT.parts().position(|one| Some(one.id) == part);
                    let color = ui_color(indicator.color());
                    assert_eq!(colors[at.unwrap()], color, "{kind:?} {indicator:?}");
                }
            }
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
            let lights = preview(scene(effect, EdgeLight::LikeKeys), own, |_| {}, true);
            let picture = lights(Duration::ZERO);

            assert!(
                picture
                    .next_in
                    .is_none_or(|next| next >= Duration::from_millis(50))
            );
            assert_eq!(picture.next_in.is_none(), kind.is_still());
        }
    }

    #[test]
    fn preview_of_the_heat_map_has_warm_and_cold_keys() {
        let lights = lights("heat #00ff00 #ff0000");
        for seconds in [0, 7, 100] {
            let picture = lights(Duration::from_secs(seconds));

            let count =
                |is: fn(&Color) -> bool| picture.colors.iter().filter(|one| is(one)).count();
            assert!(count(|color| color.r > 150) >= 2, "often pressed");
            assert!(
                count(|color| color.g > 150 && color.r < 50) >= 5,
                "seldom pressed"
            );
            assert_eq!(picture.next_in, Some(Duration::from_millis(200)));
        }
    }

    #[test]
    fn preview_plays_the_rainbow_of_the_edge_with_still_keys() {
        for text in ["static", "gradient"] {
            let own = LightFrame::filled(RgbColor::new(9, 9, 9));
            let effect = text.parse().unwrap();
            let lights = preview(scene(effect, EdgeLight::Rainbow), own, |_| {}, true);

            let (start, later) = (lights(Duration::ZERO), lights(Duration::from_secs(3)));

            assert_eq!(start.next_in, Some(Duration::from_millis(100)));
            for (part, (one, other)) in K100_LAYOUT
                .parts()
                .zip(start.colors.iter().zip(&later.colors))
            {
                if part.kind == PartKind::Edge {
                    assert_ne!(one, other, "{text}: {:?}", part.id);
                }
                assert!(part.kind != PartKind::Key || part.id == PartId(137) || one == other);
            }
        }
    }

    #[test]
    fn sample_presses_go_over_many_keys() {
        let parts: std::collections::BTreeSet<_> = (0..200_u32)
            .flat_map(|press| {
                let glow = LightEffect {
                    kind: EffectKind::KeyGlow,
                    ..LightEffect::default()
                };
                sample_presses(&K100_LAYOUT, glow, SAMPLE_PRESS * press)
            })
            .map(|press| press.part)
            .collect();

        assert!(parts.len() > 100, "{}", parts.len());
    }

    #[test]
    fn still_lights_are_brighter_but_keep_the_colors_of_the_effect() {
        let cyan = LightFrame::filled(RgbColor::new(0, 0xCC, 0xFF));
        let frame = |effect: &str| {
            let scene = scene(effect.parse().unwrap(), EdgeLight::LikeKeys);
            still_lights(scene, &cyan)
        };
        let colors = |effect| {
            let frame = frame(effect);
            let parts = K100_LAYOUT.parts();
            parts.map(|part| frame.color(part.id)).collect::<Vec<_>>()
        };

        let fire = colors("fire two #ff6600 #ffcc00 2");
        assert!(fire.iter().all(|color| color.b < color.r), "{fire:?}");
        // The bars stand out from the keys that wait for the sound.
        let music = colors("music two #00cc44 #ffcc00");
        let bars = music.iter().filter(|color| color.b < color.g / 2);
        let bright = bars.clone().filter(|bar| brightest(**bar) > 0xC0).count();
        assert!(bright > 20, "{music:?}");
        assert!(bars.count() < music.len() / 4 * 3, "{music:?}");
    }

    #[test]
    fn still_lights_of_every_effect_have_no_dark_part() {
        let color = RgbColor::new(0, 0xCC, 0xFF);
        let is_lit = |layout: &KeyboardLayout, frame: &LightFrame| {
            let mut parts = layout.parts();
            // Darker ones look grey, as if they were off.
            parts.all(|part| brightest(frame.color(part.id)) > 0x90)
        };
        for kind in EffectKind::ALL {
            let effect = LightEffect {
                kind,
                ..LightEffect::default()
            };
            let scene = scene(effect, EdgeLight::LikeKeys);
            let frame = still_lights(scene, &LightFrame::filled(color));
            assert!(is_lit(&K100_LAYOUT, &frame), "{kind:?}");
        }
        for options in ONIONITE_LIGHT.effects {
            for (is_on, color) in [
                (true, StoredColor::One(color)),
                (true, StoredColor::Unknown),
                (false, StoredColor::Rainbow),
            ] {
                let light = StoredLight {
                    is_on,
                    effect: Some(options.effect),
                    brightness: Brightness::FULL,
                    speed: LightSpeed::DEFAULT,
                    direction: options.directions.first().copied(),
                    color,
                };
                let layout = &ALU104_LAYOUT;
                let frame = still_stored_lights(StoredScene { layout, light });
                assert!(is_lit(layout, &frame), "{light:?}");
            }
        }
    }

    #[test]
    fn still_lights_keep_a_light_that_the_user_switched_off() {
        let black = LightFrame::filled(RgbColor::new(0, 0, 0));
        let scene = scene(LightEffect::default(), EdgeLight::Own);
        assert_eq!(still_lights(scene, &black), black);
    }
}
