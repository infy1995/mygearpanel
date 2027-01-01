//! Platform independent UI of MyGearPanel: theme, layout, widgets and input.
//!
//! This crate draws nothing itself and calls no OS function. It describes
//! the screen as a tree of [`Element`]s built from reusable widgets
//! ([`widget`]), lays it out, and paints it through the [`Canvas`] trait.
//! A platform backend (mygearpanel-win on Windows) implements [`Canvas`] and
//! feeds input events into a [`Program`]. Because everything here is plain
//! safe Rust, every widget is unit tested on any OS with a
//! [`RecordingCanvas`].
//!
//! - [`theme`]: design tokens (colors, spacing, radii, fonts, icons),
//! - [`geometry`]: points, sizes and rectangles in DIPs,
//! - [`growth()`]: how much larger everything is in a large window,
//! - [`hsv`]: colors as hue, saturation and value,
//! - [`path`]: closed shapes with curves,
//! - [`canvas`]: the drawing API and the recording canvas for tests,
//! - [`element`]: the element tree, layout and hit testing,
//! - [`program`]: the Elm-style loop (model, update, view) and input,
//! - [`held_key`]: the keys that are down on the keyboard, for a drawing of it,
//! - [`widget`]: the reusable widgets,
//! - [`tell`]: what the page says, for a screen reader,
//! - [`shell`]: taskbar widgets, tray icon and menu as plain data.
//!
//! # Examples
//!
//! ```
//! use mygearpanel_ui::widget::{Button, Card, Label};
//! use mygearpanel_ui::{Element, Program, RecordingCanvas, Size, Theme};
//!
//! #[derive(Clone)]
//! enum Msg {
//!     Increment,
//! }
//!
//! fn view(count: &u32) -> Element<Msg> {
//!     Card::new()
//!         .child(Label::new(count.to_string()))
//!         .child(Button::primary("Add one").on_click(Msg::Increment))
//!         .into()
//! }
//!
//! let mut program = Program::new(0, |count: &mut u32, Msg::Increment| *count += 1, view, Theme::dark());
//! let mut text = RecordingCanvas::new();
//! program.resize(Size::new(300.0, 200.0), &mut text);
//! program.dispatch(Msg::Increment, &mut text);
//! assert_eq!(*program.model(), 1);
//! ```

#![forbid(unsafe_code)]

mod arrange;
pub mod canvas;
pub mod element;
pub mod geometry;
pub mod growth;
pub mod held_key;
pub mod hsv;
pub mod path;
pub mod program;
pub mod raw_key;
pub mod shell;
pub mod tell;
pub mod theme;
pub mod widget;

pub use arrange::{DeskItem, DrawingRoom};
pub use canvas::{Canvas, RecordingCanvas, TextMeasure};
pub use element::{Align, Drag, Element, Length, Pick, Replay, Typing, Zoom};
pub use geometry::{Point, Rect, Size};
pub use growth::growth;
pub use held_key::{HeldKey, ScanCode};
pub use hsv::Hsv;
pub use path::{Placing, Step};
pub use program::{Cursor, DoubleClick, InputEvent, Key, Program, Proxy};
pub use raw_key::{RawKey, RawKeyChange};
pub use theme::{Color, Glyph, Space, TextRole, Theme};
