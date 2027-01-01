//! The drawing of every mouse: a body with two main buttons and a wheel, and the buttons that
//! its driver declares.

use mygearpanel_core::DeviceParts;
use mygearpanel_ui::widget::{CALLOUT_ROOM, Outline, Shape, ShapeLook};
use mygearpanel_ui::{Point, Rect, Step};

use super::{Sheet, shape};

/// The part of both main buttons.
pub(crate) const MAIN_BUTTONS: usize = 0;

/// The part of the wheel.
pub(crate) const WHEEL: usize = 1;

/// The part of the sensitivity, which is written on the palm.
pub(crate) const DPI: usize = 2;

/// Where the line to the text about the main buttons begins.
pub(crate) const ON_MAIN_BUTTON: Point = Point::new(60.0, 176.0);

/// Where the line to the text about the wheel begins.
pub(crate) const ON_WHEEL: Point = Point::new(5.0, 85.0);

/// The middle of the line that the sensitivity stands on.
pub(crate) const ON_PALM: Point = Point::new(0.0, 350.0);

/// What the drawing lies on.
pub(crate) const SHEET: Sheet = Sheet {
    units: Rect::new(-128.0, 0.0, 256.0, 484.0),
    beside: CALLOUT_ROOM,
    rows: (0.0, 0.0),
};

const BODY: Shape = shape(
    Outline::Path(&[
        Step::Move(0.0, 2.0),
        Step::Curve([62.0, 2.0, 104.0, 22.0, 115.0, 78.0]),
        Step::Curve([122.0, 120.0, 114.0, 172.0, 114.0, 222.0]),
        Step::Curve([114.0, 270.0, 126.0, 306.0, 125.0, 356.0]),
        Step::Curve([123.0, 430.0, 70.0, 479.0, 0.0, 479.0]),
        Step::Curve([-70.0, 479.0, -123.0, 430.0, -125.0, 356.0]),
        Step::Curve([-126.0, 306.0, -114.0, 270.0, -114.0, 222.0]),
        Step::Curve([-114.0, 172.0, -122.0, 120.0, -115.0, 78.0]),
        Step::Curve([-104.0, 22.0, -62.0, 2.0, 0.0, 2.0]),
    ]),
    ShapeLook::Body,
    (2.0, 479.0),
    None,
);

/// The buttons on the left side, the front one first. On the right they are mirrored.
const SIDE_BUTTONS: [Shape; 2] = [
    shape(
        Outline::Path(&[
            Step::Move(-108.0, 150.0),
            Step::Curve([-116.0, 149.0, -121.0, 154.0, -121.0, 163.0]),
            Step::Curve([-120.0, 180.0, -119.0, 194.0, -118.0, 207.0]),
            Step::Curve([-117.0, 214.0, -113.0, 217.0, -108.0, 216.0]),
            Step::Curve([-103.0, 215.0, -101.0, 211.0, -101.0, 205.0]),
            Step::Line(-101.0, 161.0),
            Step::Curve([-101.0, 154.0, -103.0, 151.0, -108.0, 150.0]),
        ]),
        ShapeLook::Quiet,
        (150.0, 294.0),
        None,
    ),
    shape(
        Outline::Path(&[
            Step::Move(-108.0, 225.0),
            Step::Curve([-114.0, 224.0, -118.0, 228.0, -118.0, 235.0]),
            Step::Curve([-118.0, 252.0, -120.0, 268.0, -123.0, 281.0]),
            Step::Curve([-125.0, 290.0, -121.0, 295.0, -115.0, 294.0]),
            Step::Curve([-108.0, 293.0, -104.0, 287.0, -103.0, 279.0]),
            Step::Curve([-101.0, 264.0, -101.0, 250.0, -101.0, 236.0]),
            Step::Curve([-101.0, 229.0, -103.0, 226.0, -108.0, 225.0]),
        ]),
        ShapeLook::Quiet,
        (150.0, 294.0),
        None,
    ),
];

/// The left main button. The right one is mirrored.
const MAIN_BUTTON: Shape = shape(
    Outline::Path(&[
        Step::Move(-13.0, 12.0),
        Step::Curve([-58.0, 14.0, -93.0, 32.0, -104.0, 80.0]),
        Step::Curve([-110.0, 114.0, -104.0, 158.0, -103.0, 192.0]),
        Step::Curve([-102.0, 206.0, -96.0, 212.0, -84.0, 214.0]),
        Step::Curve([-58.0, 219.0, -34.0, 221.0, -13.0, 221.0]),
        Step::Curve([-7.0, 221.0, -4.0, 218.0, -4.0, 212.0]),
        Step::Line(-4.0, 21.0),
        Step::Curve([-4.0, 15.0, -7.0, 12.0, -13.0, 12.0]),
    ]),
    ShapeLook::Part,
    (12.0, 221.0),
    Some(MAIN_BUTTONS),
);

const PALM: Shape = shape(
    Outline::Path(&[
        Step::Move(-94.0, 224.0),
        Step::Curve([-64.0, 230.0, -32.0, 232.0, 0.0, 232.0]),
        Step::Curve([32.0, 232.0, 64.0, 230.0, 94.0, 224.0]),
        Step::Curve([101.0, 223.0, 104.0, 227.0, 104.0, 234.0]),
        Step::Curve([105.0, 276.0, 116.0, 312.0, 115.0, 356.0]),
        Step::Curve([113.0, 424.0, 66.0, 469.0, 0.0, 469.0]),
        Step::Curve([-66.0, 469.0, -113.0, 424.0, -115.0, 356.0]),
        Step::Curve([-116.0, 312.0, -105.0, 276.0, -104.0, 234.0]),
        Step::Curve([-104.0, 227.0, -101.0, 223.0, -94.0, 224.0]),
    ]),
    ShapeLook::Shell,
    (224.0, 469.0),
    None,
);

/// The slot of the wheel, which takes its clicks too.
const WHEEL_SLOT: Shape = shape(
    Outline::Rounded(Rect::new(-16.0, 44.0, 32.0, 88.0), 16.0),
    ShapeLook::Groove,
    (44.0, 132.0),
    Some(WHEEL),
);

const WHEEL_SHAPE: Shape = shape(
    Outline::Rounded(Rect::new(-9.5, 52.0, 19.0, 72.0), 9.5),
    ShapeLook::Raised,
    (52.0, 124.0),
    Some(WHEEL),
);

const DPI_BUTTON: Shape = shape(
    Outline::Rounded(Rect::new(-8.0, 152.0, 16.0, 40.0), 8.0),
    ShapeLook::Quiet,
    (152.0, 192.0),
    None,
);

/// Returns the shapes of a mouse with `parts`. Of more than two buttons on a side it shows two.
pub(crate) fn mouse(parts: DeviceParts) -> Vec<Shape> {
    let sides = [(parts.left_buttons, false), (parts.right_buttons, true)];
    let side_buttons = sides.into_iter().flat_map(|(count, mirrored)| {
        let buttons = SIDE_BUTTONS.into_iter().take(count.into());
        buttons.map(move |button| Shape { mirrored, ..button })
    });
    let right_main_button = Shape {
        mirrored: true,
        ..MAIN_BUTTON
    };
    let above = [
        MAIN_BUTTON,
        right_main_button,
        PALM,
        WHEEL_SLOT,
        WHEEL_SHAPE,
    ];
    [BODY]
        .into_iter()
        .chain(side_buttons)
        .chain(above)
        .chain(parts.dpi_button.then_some(DPI_BUTTON))
        .collect()
}
