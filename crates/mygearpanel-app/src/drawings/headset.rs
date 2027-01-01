//! The drawing of every headset: a band with a pad, two cups, and what the headset has on them.

use mygearpanel_ui::widget::{Outline, Shape, ShapeLook};
use mygearpanel_ui::{Point, Rect, Step};

use super::{Sheet, shape};

/// The part of the plates of both cups.
pub(crate) const CUPS: usize = 0;

/// The part of the volume limiter, which only its row shows.
pub(crate) const LIMITER: usize = 1;

/// The part of the wheel.
pub(crate) const WHEEL: usize = 2;

/// The part of the button.
pub(crate) const BUTTON: usize = 3;

/// The part of the microphone.
pub(crate) const MICROPHONE: usize = 4;

/// The middle of the microphone, where its sign stands.
pub(crate) const ON_MICROPHONE: Point = Point::new(73.0, 435.0);

/// What the drawing lies on. Its rows stand between the cups.
pub(crate) const SHEET: Sheet = Sheet {
    units: Rect::new(-248.0, 0.0, 496.0, 456.0),
    beside: 0.0,
    rows: (-108.0, 108.0),
};

/// What a headset has on its left cup. On the drawing that is the right one: it shows the
/// headset from the front.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct HeadsetShapes {
    /// Whether its microphone is muted; `None` without one.
    pub microphone: Option<bool>,
    /// Whether it has a wheel.
    pub wheel: bool,
    /// Whether it has a button.
    pub button: bool,
    /// What the plates of the cups are a part of.
    pub cups: Option<usize>,
}

const PAD: Shape = shape(
    Outline::Path(&[
        Step::Move(-126.0, 103.0),
        Step::Curve([-98.0, 64.0, -56.0, 46.0, 0.0, 46.0]),
        Step::Curve([56.0, 46.0, 98.0, 64.0, 126.0, 103.0]),
        Step::Curve([132.0, 114.0, 122.0, 123.0, 112.0, 114.0]),
        Step::Curve([84.0, 86.0, 48.0, 74.0, 0.0, 74.0]),
        Step::Curve([-48.0, 74.0, -84.0, 86.0, -112.0, 114.0]),
        Step::Curve([-122.0, 123.0, -132.0, 114.0, -126.0, 103.0]),
    ]),
    ShapeLook::Frame,
    (11.5, 116.0),
    None,
);

const BAND: Shape = shape(
    Outline::Path(&[
        Step::Move(-192.0, 192.0),
        Step::Curve([-198.0, 74.0, -122.0, 6.0, 0.0, 6.0]),
        Step::Curve([122.0, 6.0, 198.0, 74.0, 192.0, 192.0]),
        Step::Curve([192.0, 199.0, 188.0, 203.0, 181.0, 203.0]),
        Step::Line(171.0, 203.0),
        Step::Curve([164.0, 203.0, 161.0, 199.0, 161.0, 192.0]),
        Step::Curve([163.0, 102.0, 104.0, 36.0, 0.0, 36.0]),
        Step::Curve([-104.0, 36.0, -163.0, 102.0, -161.0, 192.0]),
        Step::Curve([-161.0, 199.0, -164.0, 203.0, -171.0, 203.0]),
        Step::Line(-181.0, 203.0),
        Step::Curve([-188.0, 203.0, -192.0, 199.0, -192.0, 192.0]),
    ]),
    ShapeLook::Frame,
    (-91.0, 203.0),
    None,
);

/// What holds the left cup. Its colors pass into each other so far apart that it has one.
const STEM: Shape = shape(
    Outline::Path(&[
        Step::Move(168.0, 198.0),
        Step::Line(184.0, 198.0),
        Step::Curve([185.0, 214.0, 190.0, 226.0, 200.0, 238.0]),
        Step::Line(178.0, 246.0),
        Step::Curve([171.0, 232.0, 168.0, 216.0, 168.0, 198.0]),
    ]),
    ShapeLook::Raised,
    (-6578.0, 3422.0),
    None,
);

const BUTTON_SHAPE: Shape = shape(
    Outline::Path(&[
        Step::Move(237.0, 283.9),
        Step::Line(240.9, 284.8),
        Step::Curve([245.2, 285.7, 247.9, 290.0, 246.9, 294.3]),
        Step::Line(244.7, 304.1),
        Step::Curve([243.7, 308.4, 239.4, 311.1, 235.1, 310.1]),
        Step::Line(231.2, 309.2),
        Step::Curve([226.9, 308.2, 224.2, 303.9, 225.2, 299.6]),
        Step::Line(227.4, 289.8),
        Step::Curve([228.4, 285.5, 232.7, 282.9, 237.0, 283.9]),
    ]),
    ShapeLook::Raised,
    (280.0, 327.1),
    Some(BUTTON),
);

const WHEEL_SHAPE: Shape = shape(
    Outline::Path(&[
        Step::Move(233.9, 324.2),
        Step::Line(237.8, 325.1),
        Step::Curve([242.6, 326.2, 245.7, 331.0, 244.5, 335.9]),
        Step::Line(237.3, 367.1),
        Step::Curve([236.2, 371.9, 231.4, 374.9, 226.5, 373.8]),
        Step::Line(222.6, 372.9),
        Step::Curve([217.8, 371.8, 214.8, 366.9, 215.9, 362.1]),
        Step::Line(223.1, 330.9),
        Step::Curve([224.2, 326.1, 229.1, 323.1, 233.9, 324.2]),
    ]),
    ShapeLook::Raised,
    (322.0, 401.4),
    Some(WHEEL),
);

/// What holds the microphone. It is lighter at its lower end.
const ARM: Shape = shape(
    Outline::Path(&[
        Step::Move(194.0, 398.0),
        Step::Curve([184.0, 442.0, 138.0, 454.0, 82.0, 445.0]),
        Step::Curve([75.0, 443.0, 76.0, 431.0, 83.0, 432.0]),
        Step::Curve([128.0, 438.0, 160.0, 426.0, 172.0, 392.0]),
    ]),
    ShapeLook::Raised,
    (573.0, 392.0),
    None,
);

const MICROPHONE_SHAPE: Shape = shape(
    Outline::Rounded(Rect::new(48.0, 418.0, 50.0, 34.0), 17.0),
    ShapeLook::Raised,
    (418.0, 452.0),
    Some(MICROPHONE),
);

/// The left cup: its plate, the rim and the cushion. The right one is mirrored.
const CUP: [Shape; 3] = [
    Shape {
        shade: (Point::new(196.0, 240.0), Point::new(214.0, 420.0)),
        ..shape(
            Outline::Path(&[
                Step::Move(217.7, 220.9),
                Step::Curve([238.0, 230.7, 246.0, 267.4, 239.1, 315.1]),
                Step::Curve([230.3, 366.5, 209.2, 408.8, 183.4, 427.5]),
                Step::Curve([177.1, 432.2, 170.6, 433.8, 168.4, 430.2]),
                Step::Curve([192.7, 378.3, 216.1, 277.0, 217.7, 220.9]),
            ]),
            ShapeLook::Frame,
            (240.0, 420.0),
            Some(CUPS),
        )
    },
    shape(
        Outline::Path(&[
            Step::Move(210.1, 218.1),
            Step::Curve([210.2, 275.6, 186.8, 376.9, 161.1, 430.5]),
            Step::Curve([165.5, 433.6, 170.1, 431.6, 173.2, 427.2]),
            Step::Curve([196.0, 377.0, 218.5, 279.6, 219.7, 225.5]),
            Step::Curve([218.9, 220.1, 215.5, 217.3, 210.1, 218.1]),
        ]),
        ShapeLook::Rim,
        (220.0, 430.0),
        None,
    ),
    Shape {
        shade: (Point::new(206.0, 230.0), Point::new(130.0, 410.0)),
        ..shape(
            Outline::Path(&[
                Step::Move(205.0, 213.8),
                Step::Curve([181.4, 200.2, 157.2, 216.2, 141.9, 255.7]),
                Step::Curve([128.5, 291.6, 118.2, 336.5, 116.4, 370.9]),
                Step::Curve([113.6, 405.2, 126.8, 427.8, 148.0, 429.6]),
                Step::Curve([158.2, 429.9, 164.2, 426.1, 168.4, 416.8]),
                Step::Curve([188.4, 370.1, 208.9, 281.5, 211.6, 229.7]),
                Step::Curve([211.4, 221.5, 209.4, 216.9, 205.0, 213.8]),
            ]),
            ShapeLook::Cushion,
            (230.0, 410.0),
            None,
        )
    },
];

/// Returns the shapes of a headset with `parts`.
pub(crate) fn headset(parts: HeadsetShapes) -> Vec<Shape> {
    let mirrored = |shape| Shape {
        mirrored: true,
        ..shape
    };
    let mut cup = CUP;
    cup[0].part = parts.cups;
    let microphone = parts.microphone.map(|is_muted| Shape {
        warns: is_muted,
        ..MICROPHONE_SHAPE
    });
    // The cups cover the inner ends of what is on them.
    [PAD, BAND, STEM, mirrored(STEM)]
        .into_iter()
        .chain(parts.button.then_some(BUTTON_SHAPE))
        .chain(parts.wheel.then_some(WHEEL_SHAPE))
        .chain(microphone.map(|_| ARM))
        .chain(cup)
        .chain(cup.map(mirrored))
        .chain(microphone)
        .collect()
}
