//! The drawings of devices that are no keyboards: one mouse and one headset for all, made of
//! the parts that the device has.
//!
//! The shapes are plain data in the module of each drawing, in units of its own with x = 0 in
//! the middle. What is written on them comes from the page of the kind of device.

use mygearpanel_ui::widget::{Note, Outline, Shape, ShapeLook, ShapeMap};
use mygearpanel_ui::{DrawingRoom, Point, Rect};

use crate::app::{DeviceTab, Msg};
use crate::device_tabs::tabs_of;
use crate::devices::DeviceView;
use crate::keyboard_page::Drawing;

pub(crate) mod headset;
pub(crate) mod mouse;

pub(crate) use headset::{HeadsetShapes, headset};
pub(crate) use mouse::mouse;

/// What a drawing lies on.
pub(crate) struct Sheet {
    /// The place that its shapes fill, in units.
    pub units: Rect,
    /// The room kept on its right for texts, in DIPs.
    pub beside: f32,
    /// Where its rows of texts begin and end across, in units.
    pub rows: (f32, f32),
}

/// A text or sign of a part, and where the part is set.
pub(crate) struct PartNote {
    /// The number of the part in its drawing.
    pub part: usize,
    /// The tab with its options.
    pub tab: DeviceTab,
    /// The text or sign.
    pub note: Note,
}

impl Sheet {
    /// Returns the drawing of `view` made of `shapes`, with `notes`. A click on a part opens
    /// the tab of its note. A part without a note, or whose tab `view` has not, takes none.
    pub fn drawing(
        &self,
        view: &DeviceView,
        mut shapes: Vec<Shape>,
        notes: Vec<PartNote>,
    ) -> Drawing {
        let tabs = tabs_of(view);
        let opened = |note: &PartNote| {
            let tab = tabs.iter().position(|&tab| tab == note.tab)?;
            Some((note.part, tab))
        };
        let opened: Vec<(usize, usize)> = notes.iter().filter_map(opened).collect();
        let tab_of = move |part| {
            let mut opened = opened.iter();
            opened.find(|(of, _)| *of == part).map(|&(_, tab)| tab)
        };
        let target = |part: &usize| tab_of(*part).is_some();
        for shape in &mut shapes {
            shape.part = shape.part.filter(target);
        }
        let (left, right) = self.rows;
        let map = ShapeMap::new(self.units, shapes)
            .beside(self.beside)
            .rows(left, right)
            .enabled(view.connection.is_some());
        let map = notes
            .into_iter()
            .fold(map, |map, PartNote { part, note, .. }| {
                map.note(Some(part).filter(target), note)
            });
        let room = DrawingRoom {
            proportion: self.units.height / self.units.width,
            beside: self.beside,
        };
        let drawing = map
            .on_part(move |part| tab_of(part).map(Msg::SelectTab))
            .key("drawing");
        (drawing, room)
    }
}

/// Returns a shape whose colors pass into each other from the height `from` to the height `to`.
const fn shape(
    outline: Outline,
    look: ShapeLook,
    (from, to): (f32, f32),
    part: Option<usize>,
) -> Shape {
    Shape {
        outline,
        mirrored: false,
        look,
        shade: (Point::new(0.0, from), Point::new(0.0, to)),
        part,
        warns: false,
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::DeviceParts;
    use mygearpanel_ui::theme::Theme;
    use mygearpanel_ui::{InputEvent, Program, RecordingCanvas, Size, Step};

    use super::*;

    /// Returns every point of `shape` on its side of the drawing.
    fn points(shape: &Shape) -> Vec<(f32, f32)> {
        let points = match shape.outline {
            Outline::Path(steps) => steps
                .iter()
                .flat_map(|step| match *step {
                    Step::Move(x, y) | Step::Line(x, y) => vec![(x, y)],
                    Step::Curve([x1, y1, x2, y2, x, y]) => vec![(x1, y1), (x2, y2), (x, y)],
                })
                .collect(),
            Outline::Rounded(rect, _) => {
                vec![(rect.x, rect.y), (rect.right(), rect.bottom())]
            }
            Outline::Line(from, to) => vec![(from.x, from.y), (to.x, to.y)],
        };
        let side = if shape.mirrored { -1.0 } else { 1.0 };
        points.into_iter().map(|(x, y)| (x * side, y)).collect()
    }

    /// Checks that every point of `shapes` lies on `sheet`.
    fn assert_inside(shapes: &[Shape], sheet: &Sheet) {
        for (x, y) in shapes.iter().flat_map(points) {
            let units = sheet.units;
            let is_inside =
                (units.x..=units.right()).contains(&x) && (units.y..=units.bottom()).contains(&y);
            assert!(is_inside, "{x}, {y}");
        }
    }

    #[test]
    fn every_combination_of_parts_can_be_drawn() {
        for (left, right) in (0..=2).flat_map(|left| [0, 1, 2, 5].map(|right| (left, right))) {
            for dpi_button in [false, true] {
                let shapes = mouse(DeviceParts {
                    left_buttons: left,
                    right_buttons: right,
                    dpi_button,
                });

                assert_inside(&shapes, &mouse::SHEET);
                // Buttons that cannot be set: on the left, on the right and in the middle.
                let quiet = shapes.iter().filter(|it| it.look == ShapeLook::Quiet);
                let mut counts = [0, 0, 0];
                for points in quiet.map(points) {
                    let side = if points.iter().all(|(x, _)| *x < 0.0) {
                        0
                    } else if points.iter().all(|(x, _)| *x > 0.0) {
                        1
                    } else {
                        2
                    };
                    counts[side] += 1;
                }
                let expected = [left, right.min(2), u8::from(dpi_button)];
                assert_eq!(counts, expected, "{left}, {right}, {dpi_button}");
                for part in [mouse::MAIN_BUTTONS, mouse::WHEEL] {
                    assert!(shapes.iter().any(|it| it.part == Some(part)), "{part}");
                }
            }
        }
    }

    /// Returns every headset that the shapes can show.
    fn every_headset() -> impl Iterator<Item = HeadsetShapes> {
        let microphones = [None, Some(false), Some(true)].into_iter();
        let all = microphones.flat_map(|it| (0..4_u8).map(move |bits| (it, bits)));
        all.map(|(microphone, bits)| HeadsetShapes {
            microphone,
            wheel: bits & 1 != 0,
            button: bits & 2 != 0,
            cups: Some(headset::CUPS),
        })
    }

    /// Returns the middle of everything that `shape` covers.
    fn middle(shape: &Shape) -> Point {
        let points = points(shape);
        let (xs, ys): (Vec<f32>, Vec<f32>) = points.into_iter().unzip();
        let middle = |all: &[f32]| {
            let least = all.iter().copied().fold(f32::MAX, f32::min);
            least.midpoint(all.iter().copied().fold(f32::MIN, f32::max))
        };
        Point::new(middle(&xs), middle(&ys))
    }

    /// Returns the parts that a click at `at` on `shapes` picks.
    fn clicked(shapes: &[Shape], at: Point) -> Vec<usize> {
        let units = headset::SHEET.units;
        let map = ShapeMap::new(units, shapes.to_vec());
        let view = move |_: &Vec<usize>| map.clone().on_part(Some);
        let pick = |picked: &mut Vec<usize>, part| picked.push(part);
        let mut program = Program::new(Vec::new(), pick, view, Theme::dark());
        let mut text = RecordingCanvas::new();
        program.resize(Size::new(units.width, units.height), &mut text);
        let at = Point::new(at.x - units.x, at.y - units.y);
        program.handle(InputEvent::PointerPressed(at), &mut text);
        program.handle(InputEvent::PointerReleased(at), &mut text);
        program.model().clone()
    }

    #[test]
    fn every_combination_of_headset_parts_can_be_drawn() {
        for parts in every_headset() {
            let shapes = headset(parts);

            assert_inside(&shapes, &headset::SHEET);
            // The cup covers the inner ends of the wheel and the button.
            for (part, is_there, seen) in [
                (
                    headset::MICROPHONE,
                    parts.microphone.is_some(),
                    (73.0, 435.0),
                ),
                (headset::WHEEL, parts.wheel, (237.0, 350.0)),
                (headset::BUTTON, parts.button, (244.5, 296.0)),
            ] {
                let found = shapes.iter().filter(|it| it.part == Some(part));
                assert_eq!(found.count(), usize::from(is_there), "{part}, {parts:?}");
                if is_there {
                    let at = Point::new(seen.0, seen.1);
                    assert_eq!(clicked(&shapes, at), [part], "{parts:?}");
                }
            }
        }
    }

    #[test]
    fn left_of_the_wearer_is_right_of_the_middle() {
        let shapes = headset(HeadsetShapes {
            microphone: Some(false),
            wheel: true,
            button: true,
            ..HeadsetShapes::default()
        });

        let with_part = shapes.iter().filter(|shape| shape.part.is_some());
        let sides: Vec<bool> = with_part.map(|shape| middle(shape).x > 0.0).collect();

        assert_eq!(sides, [true; 3]);
    }
}
