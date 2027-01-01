//! Reusable widgets: the only building blocks of the app's screens.
//!
//! Every visual element is a widget in its own file here. A widget is a
//! small builder that turns into an [`Element`](crate::Element), either a
//! leaf that paints itself or a stack composed of other widgets
//! ([`StatTile`] is a [`Card`] holding [`Icon`]s and [`Label`]s). Widgets
//! take every color and size from the [`Theme`](crate::Theme).

mod badge;
mod banner;
mod battery_badge;
mod button;
mod card;
mod choices;
mod color_field;
mod color_sample;
mod color_strip;
mod color_swatch;
mod device_line;
mod device_picture;
mod drawing_button;
mod equalizer;
mod face;
mod gradient_bar;
mod group;
mod help_button;
mod hex_field;
mod icon;
mod key_caps;
mod label;
mod level_chart;
mod menu;
mod nav_item;
mod number_field;
mod numbered_name;
mod page_head;
mod pair_scene;
mod part_map;
mod pixel_screen;
mod progress_bar;
mod ring;
mod ring_gauge;
mod scroll_bar;
mod shape_map;
mod sidebar;
mod slider;
mod span_row;
mod stat_tile;
mod steps;
mod surface;
mod switch;
mod tabs;
mod text_field;
mod tiles;
mod time_line;

pub use badge::Badge;
pub use banner::{Banner, BannerTone};
pub use battery_badge::{BATTERY_BADGE_SIZE, BatteryBadge, LOW_BATTERY_PERCENT, is_low};
pub use button::{Button, ButtonVariant};
pub use card::Card;
pub use choices::{ChoiceButton, Choices, Toggles};
pub use color_field::{ColorField, Picking};
pub use color_strip::ColorStrip;
pub use color_swatch::ColorSwatch;
pub use device_line::DeviceLine;
pub use device_picture::{DevicePicture, PictureKind, PlugPicture};
pub use drawing_button::DrawingButton;
pub use equalizer::Equalizer;
pub use gradient_bar::{BarChange, GradientBar, GradientStop};
pub use group::{Group, Groups};
pub use help_button::HelpButton;
pub use hex_field::HexField;
pub use icon::{Icon, IconTone};
pub use key_caps::KeyCaps;
pub use label::Label;
pub use level_chart::{LevelChart, LevelLine, LevelPoint, Readout};
pub use menu::{Menu, MenuItem};
pub use nav_item::{BarState, BarTone, NavItem};
pub use number_field::NumberField;
pub use page_head::PageHead;
pub use pair_scene::{PairExample, PairScene, PairTexts};
pub use part_map::{
    EDGE_LIGHTS_BODY_MARGIN, KEYS_BODY_MARGIN, MapLights, MapPart, MapPick, MapSign, PartMap,
    PartTone,
};
pub use pixel_screen::PixelScreen;
pub use progress_bar::ProgressBar;
pub(crate) use ring::{paint_outer_ring, ring_reach};
pub use ring_gauge::RingGauge;
pub(crate) use scroll_bar::ScrollBar;
pub use shape_map::{CALLOUT_ROOM, Note, Outline, Shape, ShapeLook, ShapeMap};
pub use sidebar::Sidebar;
pub use slider::Slider;
pub use span_row::{Span, SpanRow};
pub use stat_tile::StatTile;
pub use steps::Steps;
pub use surface::{Surface, SurfaceTone};
pub use switch::Switch;
pub use tabs::Tabs;
pub use text_field::TextField;
pub use tiles::{Tile, TileMap, Tiles};
pub use time_line::{TimeBar, TimeLine};

/// Helpers shared by the widget tests.
#[cfg(test)]
mod test_support {
    use crate::canvas::{DrawCall, FontWeight, RecordingCanvas};
    use crate::element::{Adjust, Element, Interaction};
    use crate::geometry::{Point, Rect, Size};
    use crate::theme::{Color, Theme};

    /// Lays `element` out at the origin in `size`, paints it with `hovered`
    /// under the mouse (if any), and returns it with the recorded calls.
    pub(super) fn render<Msg>(
        element: impl Into<Element<Msg>>,
        size: Size,
        hovered: Option<Point>,
    ) -> (Element<Msg>, RecordingCanvas) {
        let theme = Theme::dark();
        let mut canvas = RecordingCanvas::new();
        let mut element = element.into();
        element.layout(
            Rect::from_origin_size(Point::default(), size),
            &mut canvas,
            &theme,
        );
        let interaction = Interaction {
            hovered: hovered.and_then(|point| element.hit_test(point)),
            ..Interaction::default()
        };
        element.paint(&mut canvas, &theme, &interaction);
        (element, canvas)
    }

    /// Does the same as [`render`] with the mouse at `pointer`, for an element
    /// that follows it.
    pub(super) fn render_pointed<Msg>(
        element: impl Into<Element<Msg>>,
        size: Size,
        pointer: Point,
    ) -> (Element<Msg>, RecordingCanvas) {
        let (element, _) = render(element, size, None);
        let mut canvas = RecordingCanvas::new();
        let interaction = Interaction {
            pointer: Some(pointer),
            ..Interaction::default()
        };
        element.paint(&mut canvas, &Theme::dark(), &interaction);
        (element, canvas)
    }

    /// Returns the message of the clickable element at `point`.
    pub(super) fn message_at<Msg: Clone>(element: &Element<Msg>, point: Point) -> Option<Msg> {
        element
            .hit_test(point)
            .and_then(|id| element.message(id).cloned())
    }

    /// Returns the message of the adjustable element at `point` when the
    /// mouse is released there.
    pub(super) fn adjust_at<Msg>(element: &Element<Msg>, point: Point) -> Option<Msg> {
        let id = element.hit_test(point)?;
        let fraction = element.track_fraction(id, point, &Theme::dark())?;
        element.adjustment(id, Adjust::To(fraction))
    }

    /// Returns the message of the first adjustable element for `adjust`.
    pub(super) fn adjust_by<Msg>(element: &Element<Msg>, adjust: Adjust) -> Option<Msg> {
        element.adjustment(*element.clickable_ids().first()?, adjust)
    }

    /// Returns the natural size of `element`.
    pub(super) fn measure<Msg>(element: &Element<Msg>) -> Size {
        element.measure(
            Size::new(1000.0, 1000.0),
            &mut RecordingCanvas::new(),
            &Theme::dark(),
        )
    }

    /// What the mouse does with a control in a test.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) enum Touch {
        No,
        Hovered,
        Pressed,
    }

    /// What tells the states of a control apart.
    #[derive(Debug, Clone, Default, PartialEq)]
    pub(super) struct Look {
        /// What is filled, in the order of painting.
        pub(super) fills: Vec<Color>,
        /// The outlines and how wide they are.
        pub(super) outlines: Vec<(Color, f32)>,
        /// The color and the weight of every text.
        pub(super) texts: Vec<(Color, FontWeight)>,
    }

    /// Returns what `element` looks like in `size` while the mouse does `touch` with the
    /// first thing in it that can be clicked.
    pub(super) fn look<Msg>(element: impl Into<Element<Msg>>, size: Size, touch: Touch) -> Look {
        let (element, _) = render(element, size, None);
        let id = element.clickable_ids().first().copied();
        assert!(touch == Touch::No || id.is_some(), "nothing to click");
        let interaction = Interaction {
            hovered: id.filter(|_| touch != Touch::No),
            pressed: id.filter(|_| touch == Touch::Pressed),
            ..Interaction::default()
        };
        let mut canvas = RecordingCanvas::new();
        element.paint(&mut canvas, &Theme::dark(), &interaction);
        let mut look = Look {
            fills: canvas.fill_colors(),
            ..Look::default()
        };
        for call in canvas.calls() {
            match call {
                DrawCall::StrokeRect { stroke, .. } => {
                    look.outlines.push((stroke.color, stroke.width));
                }
                DrawCall::Text { style, .. } => look.texts.push((style.color, style.weight)),
                _ => {}
            }
        }
        look
    }

    /// Asserts that every state looks as it should, and that no two of them look the same.
    pub(super) fn assert_looks(states: &[(&str, Look, Look)]) {
        for (index, (name, shown, expected)) in states.iter().enumerate() {
            assert_eq!(shown, expected, "{name}");
            for (other, look, _) in &states[..index] {
                assert_ne!(shown, look, "{name} looks like {other}");
            }
        }
    }
}
