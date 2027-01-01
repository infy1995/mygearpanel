//! An item of the bar at the left edge of the window: a picture with a name and a state
//! below it.

use crate::canvas::{Canvas, Fill, TextAlign, TextMeasure, TextStyle};
use crate::element::{Draw, Element, Length, State};
use crate::geometry::{Rect, Size};
use crate::tell::{Kind, Telling};
use crate::theme::{Color, Glyph, TextRole, Theme};
use crate::widget::help_button::popup_text;
use crate::widget::numbered_name::{NumberedName, width_of};
use crate::widget::{DevicePicture, paint_outer_ring};

/// Room left and right of the texts: the names just fit.
const PADDING_X: f32 = 2.0;

/// Height of a line of text, whatever the font says, so all items are equally high.
const LINE_HEIGHT: f32 = 16.0;

/// How the state of a device is meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BarTone {
    /// Nothing to do: like the name of the device.
    #[default]
    Muted,
    /// It needs attention soon.
    Warning,
    /// Something failed.
    Danger,
}

/// The line below the name of a device in the bar: a short text and signs beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarState {
    text: String,
    tone: BarTone,
    /// Before the text; `true` for one in the color of a warning whatever the tone.
    signs: Vec<(Glyph, bool)>,
    /// After the text, in the color of a warning.
    warnings: Vec<Glyph>,
}

impl BarState {
    /// Creates a state that says `text`.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: BarTone::default(),
            signs: Vec::new(),
            warnings: Vec::new(),
        }
    }

    /// Returns the state in the color of `tone`.
    #[must_use]
    pub const fn tone(mut self, tone: BarTone) -> Self {
        self.tone = tone;
        self
    }

    /// Returns the state with `glyph` before the text, in the color of the text: a sign
    /// of what the text says, such as a battery before its level.
    #[must_use]
    pub fn sign(mut self, glyph: Glyph) -> Self {
        self.signs.push((glyph, false));
        self
    }

    /// Returns the state with `glyph` before the text, in the color of a warning whatever
    /// the tone: something that needs attention beside what the text says, such as a low
    /// battery before "Error".
    #[must_use]
    pub fn warning_sign_before(mut self, glyph: Glyph) -> Self {
        self.signs.push((glyph, true));
        self
    }

    /// Returns the state with `glyph` after the text, in the color of a warning whatever
    /// the tone: something else that needs attention, such as a muted microphone.
    #[must_use]
    pub fn warning_sign(mut self, glyph: Glyph) -> Self {
        self.warnings.push(glyph);
        self
    }

    /// Returns the text without the signs.
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// Returns the width of the text in `style` with all signs.
    pub(super) fn width(
        &self,
        style: &TextStyle,
        text: &mut (impl TextMeasure + ?Sized),
        theme: &Theme,
    ) -> f32 {
        self.signs_width(theme) + width_of(&self.text, style, text)
    }

    /// Paints the text with its signs in `line`, at the side that `style` says. The color of
    /// `style` is that of a state with nothing to do.
    pub(super) fn paint(
        &self,
        line: Rect,
        style: &TextStyle,
        canvas: &mut dyn Canvas,
        theme: &Theme,
    ) {
        let colors = &theme.colors;
        let color = match self.tone {
            BarTone::Muted => style.color,
            BarTone::Warning => colors.warning,
            BarTone::Danger => colors.danger,
        };
        let style = TextStyle { color, ..*style };
        let (size, gap) = (theme.metrics.icon_size_small, theme.spacing.xs);
        let signs_width = self.signs_width(theme);
        let room = (line.width - signs_width).max(0.0);
        let width = width_of(&self.text, &style, canvas).min(room);

        let free = line.width - signs_width - width;
        let mut x = match style.align {
            TextAlign::Start => line.x,
            TextAlign::Center => line.x + free / 2.0,
            TextAlign::End => line.x + free,
        };
        let sign = |x| Rect {
            x,
            width: size,
            ..line
        };
        for &(glyph, is_warning) in &self.signs {
            let color = if is_warning { colors.warning } else { color };
            canvas.icon(glyph, sign(x), size, color);
            x += size + gap;
        }
        canvas.text_trimmed(&self.text, Rect { x, width, ..line }, &style);
        x += width;
        for glyph in &self.warnings {
            x += gap;
            canvas.icon(*glyph, sign(x), size, colors.warning);
            x += size;
        }
    }

    /// Returns the width of the signs with the gaps between them and the text.
    fn signs_width(&self, theme: &Theme) -> f32 {
        let width = theme.metrics.icon_size_small + theme.spacing.xs;
        let signs = self.signs.iter().map(|_| width);
        signs.chain(self.warnings.iter().map(|_| width)).sum()
    }
}

/// An item of the [`Sidebar`](crate::widget::Sidebar): a device with its state, or another
/// page.
///
/// Its texts stay on one line each and end with an ellipsis where they do not fit, so give
/// it a [hint](Self::hint) then.
#[derive(Debug, Clone)]
pub struct NavItem<Msg> {
    face: NavItemFace,
    hint: Option<String>,
    on_click: Option<Msg>,
}

impl<Msg> NavItem<Msg> {
    /// Creates the item of a device: its `picture`, its short `name` and a line for its
    /// [state](Self::state), which keeps its place without one.
    pub fn device(picture: DevicePicture, name: impl Into<String>) -> Self {
        Self::new(Sign::Picture(picture), name.into())
    }

    /// Creates the item of a page that is no device, with `glyph` and `name`.
    pub fn glyph(glyph: Glyph, name: impl Into<String>) -> Self {
        Self::new(Sign::Glyph(glyph), name.into())
    }

    /// Returns the item with `number` after the name, for devices with the same name. The
    /// name is cut before the number is.
    #[must_use]
    pub const fn number(mut self, number: usize) -> Self {
        self.face.name.number = Some(number);
        self
    }

    /// Returns the item of a device with `state` below the name.
    #[must_use]
    pub fn state(mut self, state: BarState) -> Self {
        self.face.state = Some(state);
        self
    }

    /// Returns the item shown as the chosen one or not.
    #[must_use]
    pub const fn selected(mut self, selected: bool) -> Self {
        self.face.is_selected = selected;
        self
    }

    /// Returns the item sending `msg` when clicked.
    #[must_use]
    pub fn on_click(mut self, msg: Msg) -> Self {
        self.on_click = Some(msg);
        self
    }

    /// Returns the item with `hint` beside it while the mouse rests on it; each line of
    /// it is a paragraph. Give the element a key where two items can have the same name.
    #[must_use]
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    const fn new(sign: Sign, name: String) -> Self {
        Self {
            face: NavItemFace {
                sign,
                name: NumberedName { name, number: None },
                state: None,
                is_selected: false,
                is_tight: false,
                is_beside_scroll_bar: false,
            },
            hint: None,
            on_click: None,
        }
    }
}

impl<Msg: 'static> From<NavItem<Msg>> for Element<Msg> {
    fn from(item: NavItem<Msg>) -> Self {
        let key = item.face.name.name.clone();
        let mut element = Self::leaf(item.face).key(key).width(Length::Fill);
        // The hint says in full what the item cuts or shows with a sign.
        if let Some(hint) = &item.hint {
            element = match hint.split_once('\n') {
                Some((name, state)) => element.told(name).told_value(state),
                None => element.told(hint),
            };
        }
        let element = match item.on_click {
            Some(msg) => element.on_click(msg),
            None => element,
        };
        match item.hint {
            Some(hint) => element
                .popup_on_hover(move || popup_text(&hint), false)
                .popup_beside(),
            None => element,
        }
    }
}

/// What stands above the name of an item.
#[derive(Debug, Clone, Copy)]
enum Sign {
    Picture(DevicePicture),
    Glyph(Glyph),
}

/// What an item paints.
#[derive(Debug, Clone)]
struct NavItemFace {
    sign: Sign,
    name: NumberedName,
    state: Option<BarState>,
    is_selected: bool,
    is_tight: bool,
    is_beside_scroll_bar: bool,
}

impl NavItemFace {
    /// Returns the room above and below what is in the item.
    const fn padding_y(&self, theme: &Theme) -> f32 {
        if self.is_tight {
            theme.metrics.nav_padding_tight
        } else {
            theme.spacing.s
        }
    }

    /// Returns the gap between the picture and the name. A glyph has room around it in its
    /// box and needs none.
    const fn picture_gap(&self, theme: &Theme) -> f32 {
        match self.sign {
            Sign::Picture(_) if !self.is_tight => theme.spacing.xs,
            Sign::Picture(_) | Sign::Glyph(_) => 0.0,
        }
    }

    /// Returns the height of the texts: only a device has a state.
    const fn texts_height(&self) -> f32 {
        match self.sign {
            Sign::Picture(_) => 2.0 * LINE_HEIGHT,
            Sign::Glyph(_) => LINE_HEIGHT,
        }
    }

    /// Returns the color of the picture and the name.
    const fn color(&self, theme: &Theme) -> Color {
        if self.is_selected {
            theme.colors.text
        } else {
            theme.colors.text_muted
        }
    }
}

impl Draw for NavItemFace {
    fn measure(&self, available: Size, text: &mut dyn TextMeasure, theme: &Theme) -> Size {
        let height = 2.0 * self.padding_y(theme)
            + theme.metrics.nav_picture_height
            + self.picture_gap(theme)
            + self.texts_height();
        let style = text_style(self.color(theme), theme);
        let width = width_of(&self.name.name, &style, text) + 2.0 * PADDING_X;
        Size::new(width.min(available.width), height)
    }

    fn paint(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme, state: State) {
        let colors = &theme.colors;
        let background = match (self.is_selected, state.pressed, state.hovered) {
            (true, _, _) => Some(colors.control),
            (false, true, _) => Some(colors.control_pressed),
            (false, false, true) => Some(colors.surface),
            (false, false, false) => None,
        };
        if let Some(color) = background {
            canvas.fill_rect(rect, theme.radii.large, Fill::Solid(color));
        }

        let top = rect.y + self.padding_y(theme);
        let sign = Rect::new(rect.x, top, rect.width, theme.metrics.nav_picture_height);
        match self.sign {
            Sign::Picture(picture) => picture.paint_in(sign, self.color(theme), canvas, theme),
            Sign::Glyph(glyph) => {
                canvas.icon(
                    glyph,
                    sign,
                    theme.metrics.icon_size_large,
                    self.color(theme),
                );
            }
        }
        let name = Rect::new(
            rect.x + PADDING_X,
            sign.bottom() + self.picture_gap(theme),
            (rect.width - 2.0 * PADDING_X).max(0.0),
            LINE_HEIGHT,
        );
        let style = text_style(self.color(theme), theme);
        // A name that would reach the scroll bar ends before it; a shorter one stays put.
        let short = Rect {
            width: (name.width - theme.spacing.xs).max(0.0),
            ..name
        };
        let is_short = self.is_beside_scroll_bar && self.name.width(&style, canvas) > short.width;
        self.name
            .paint(if is_short { short } else { name }, &style, canvas, theme);
        if let Some(state) = &self.state {
            let line = Rect {
                y: name.bottom(),
                ..name
            };
            state.paint(line, &style, canvas, theme);
        }
    }

    fn tell(&self, _rect: Rect, _theme: &Theme) -> Telling {
        let state = self.state.as_ref().map(BarState::text);
        Telling {
            name: self.name.whole(),
            value: state.unwrap_or_default().to_owned(),
            is_on: Some(self.is_selected),
            ..Telling::new(Kind::Choice)
        }
    }

    fn paint_focus(&self, rect: Rect, canvas: &mut dyn Canvas, theme: &Theme) {
        paint_outer_ring(rect, theme.radii.large, theme.colors.focus, canvas, theme);
    }

    fn show_tight(&mut self, is_tight: bool) {
        self.is_tight = is_tight;
    }

    fn show_beside_scroll_bar(&mut self, is_beside: bool) {
        self.is_beside_scroll_bar = is_beside;
    }
}

/// Returns how the texts of an item look in `color`.
fn text_style(color: Color, theme: &Theme) -> TextStyle {
    let style = theme.text_style(TextRole::Caption);
    TextStyle { color, ..style }.aligned(TextAlign::Center)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{DrawCall, FontWeight, RecordingCanvas};
    use crate::geometry::Point;
    use crate::theme::FontSizes;
    use crate::widget::PictureKind;
    use crate::widget::test_support::{
        Look, Touch, assert_looks, look, measure, message_at, render,
    };

    const WIDTH: f32 = 80.0;

    fn mouse(name: &str) -> NavItem<u8> {
        let picture = DevicePicture::new(PictureKind::Mouse);
        NavItem::device(picture, name).on_click(1)
    }

    fn settings() -> NavItem<u8> {
        NavItem::glyph(Glyph::SETTINGS, "Settings").on_click(2)
    }

    fn tight(mut item: NavItem<u8>) -> NavItem<u8> {
        item.face.show_tight(true);
        item
    }

    /// Returns what `item` paints as high as it wants to be, in the width of the bar.
    fn painted(item: NavItem<u8>) -> (f32, RecordingCanvas) {
        let element: Element<u8> = item.into();
        let height = measure(&element).height;
        (height, render(element, Size::new(WIDTH, height), None).1)
    }

    /// Returns every text of `canvas` with its place and color.
    fn texts(canvas: &RecordingCanvas) -> Vec<(&str, Rect, Color)> {
        let calls = canvas.calls().iter();
        let texts = calls.filter_map(|call| match call {
            DrawCall::Text {
                text,
                rect,
                style,
                trimmed,
            } => {
                assert!(trimmed, "{text} stays on one line");
                Some((text.as_str(), *rect, style.color))
            }
            _ => None,
        });
        texts.collect()
    }

    /// Returns every glyph of `canvas` with its place, size and color.
    fn glyphs(canvas: &RecordingCanvas) -> Vec<(Glyph, Rect, f32, Color)> {
        let calls = canvas.calls().iter();
        let glyphs = calls.filter_map(|call| match *call {
            DrawCall::Icon {
                glyph,
                rect,
                size,
                color,
            } => Some((glyph, rect, size, color)),
            _ => None,
        });
        glyphs.collect()
    }

    #[test]
    fn nav_item_has_one_height_in_each_density() {
        let height = |item| painted(item).0;

        assert_eq!(height(mouse("Mouse")), 78.0, "without a state");
        assert_eq!(height(mouse("Mouse").state(BarState::new("85%"))), 78.0);
        assert_eq!(height(tight(mouse("Mouse"))), 64.0);
        assert_eq!(height(settings()), 58.0);
        assert_eq!(height(tight(settings())), 48.0);
        let long = "A name with far more letters than there is room for";
        let item = mouse(long).number(12).state(BarState::new(long));
        assert_eq!(height(item), 78.0);
    }

    #[test]
    fn nav_item_parts_stand_below_each_other_in_the_middle() {
        for (is_tight, picture, name, state) in [(false, 8.0, 38.0, 54.0), (true, 3.0, 29.0, 45.0)]
        {
            let item = mouse("Mouse").state(BarState::new("85%"));
            let (_, canvas) = painted(if is_tight { tight(item) } else { item });

            let body = canvas.calls().iter().find_map(|call| match call {
                DrawCall::StrokeRect { rect, .. } => Some(*rect),
                _ => None,
            });
            assert_eq!(body, Some(Rect::new(34.0, picture + 3.0, 12.0, 20.0)));
            let texts = texts(&canvas);
            let places: Vec<_> = texts.iter().map(|text| (text.0, text.1.y)).collect();
            assert_eq!(places, [("Mouse", name), ("85%", state)]);
            for (text, rect, _) in texts {
                assert_eq!(rect.center().x, WIDTH / 2.0, "{text}");
                assert_eq!(rect.height, 16.0, "{text}");
            }
        }
        for (is_tight, glyph, name) in [(false, 8.0, 34.0), (true, 3.0, 29.0)] {
            let (_, canvas) = painted(if is_tight {
                tight(settings())
            } else {
                settings()
            });

            let (_, rect, size, _) = glyphs(&canvas)[0];
            assert_eq!((rect.y, rect.height, size), (glyph, 26.0, 20.0));
            assert_eq!(rect.center().x, WIDTH / 2.0);
            assert_eq!(texts(&canvas)[0].1.y, name);
        }
    }

    #[test]
    fn nav_item_state_is_told_by_its_fill_and_never_by_its_weight() {
        let colors = Theme::dark().colors;
        let regular = FontWeight::Regular;
        let shown = |item: NavItem<u8>, touch| look(item, Size::new(WIDTH, 78.0), touch);
        let item = || mouse("Mouse").state(BarState::new("85%"));
        let expected = |fill: Option<Color>, color| Look {
            fills: fill.into_iter().collect(),
            outlines: vec![(color, 1.6)],
            texts: vec![(color, regular); 2],
        };

        assert_looks(&[
            (
                "rest",
                shown(item(), Touch::No),
                expected(None, colors.text_muted),
            ),
            (
                "hover",
                shown(item(), Touch::Hovered),
                expected(Some(colors.surface), colors.text_muted),
            ),
            (
                "pressed",
                shown(item(), Touch::Pressed),
                expected(Some(colors.control_pressed), colors.text_muted),
            ),
            (
                "chosen",
                shown(item().selected(true), Touch::No),
                expected(Some(colors.control), colors.text),
            ),
        ]);
        for touch in [Touch::Hovered, Touch::Pressed] {
            let chosen = shown(item().selected(true), touch);
            assert_eq!(chosen, expected(Some(colors.control), colors.text));
        }
    }

    #[test]
    fn nav_item_fill_is_as_large_as_the_item_and_rounded() {
        let (height, canvas) = painted(mouse("Mouse").selected(true));

        assert_eq!(
            canvas.calls()[0],
            DrawCall::FillRect {
                rect: Rect::new(0.0, 0.0, WIDTH, height),
                radius: Theme::dark().radii.large,
                fill: Fill::Solid(Theme::dark().colors.control),
            }
        );
    }

    #[test]
    fn nav_item_tone_colors_the_state_alone_also_while_chosen() {
        let colors = Theme::dark().colors;
        for is_selected in [false, true] {
            let own = if is_selected {
                colors.text
            } else {
                colors.text_muted
            };
            for (tone, color) in [
                (BarTone::Muted, own),
                (BarTone::Warning, colors.warning),
                (BarTone::Danger, colors.danger),
            ] {
                let state = BarState::new("Error").tone(tone);
                let (_, canvas) = painted(mouse("Mouse").state(state).selected(is_selected));

                let found: Vec<_> = texts(&canvas).iter().map(|text| text.2).collect();
                assert_eq!(found, [own, color], "{tone:?}, {is_selected}");
            }
        }
    }

    #[test]
    fn nav_item_signs_stand_before_the_text_and_warnings_after_it() {
        let theme = Theme::dark();
        let colors = &theme.colors;
        let state = BarState::new("15%")
            .tone(BarTone::Danger)
            .sign(Glyph::BATTERY_LOW)
            .warning_sign(Glyph::MIC_OFF);

        let (_, canvas) = painted(mouse("Mouse").state(state));

        let signs = glyphs(&canvas);
        let (_, text, _) = texts(&canvas)[1];
        let small = theme.metrics.icon_size_small;
        let [before, after] = signs[..] else {
            panic!("two signs: {signs:?}");
        };
        assert_eq!(
            (before.0, before.2, before.3),
            (Glyph::BATTERY_LOW, small, colors.danger)
        );
        assert_eq!(
            (after.0, after.2, after.3),
            (Glyph::MIC_OFF, small, colors.warning)
        );
        assert_eq!(text.x - before.1.right(), theme.spacing.xs);
        assert_eq!(after.1.x - text.right(), theme.spacing.xs);
        assert_eq!(f32::midpoint(before.1.x, after.1.right()), WIDTH / 2.0);
        assert_eq!(before.1.center().y, text.center().y);
    }

    #[test]
    fn nav_item_warning_sign_before_the_text_keeps_the_color_of_a_warning() {
        let colors = Theme::dark().colors;
        let state = BarState::new("Error")
            .tone(BarTone::Danger)
            .warning_sign_before(Glyph::BATTERY_LOW)
            .warning_sign(Glyph::MIC_OFF);

        let (_, canvas) = painted(mouse("Mouse").state(state));

        let signs = glyphs(&canvas);
        let found: Vec<_> = signs.iter().map(|sign| (sign.0, sign.3)).collect();
        assert_eq!(
            found,
            [
                (Glyph::BATTERY_LOW, colors.warning),
                (Glyph::MIC_OFF, colors.warning)
            ]
        );
        let (_, text, color) = texts(&canvas)[1];
        assert_eq!(color, colors.danger);
        assert!(signs[0].1.right() < text.x && text.right() < signs[1].1.x);
    }

    #[test]
    fn nav_item_text_leaves_room_for_the_signs() {
        let state = BarState::new("A state with far too many letters")
            .sign(Glyph::CHARGING)
            .warning_sign(Glyph::MIC_OFF);

        let (_, canvas) = painted(mouse("Mouse").state(state));

        let signs = glyphs(&canvas);
        assert_eq!(signs[0].1.x, PADDING_X);
        assert_eq!(signs[1].1.right(), WIDTH - PADDING_X);
        let (_, text, _) = texts(&canvas)[1];
        assert!(text.x > signs[0].1.right() && text.right() < signs[1].1.x);
    }

    #[test]
    fn nav_item_name_is_cut_before_its_number() {
        let short = painted(mouse("K100").number(2)).1;
        assert_eq!(texts(&short)[0].0, "K100 (2)");

        let name = "Superlight 2 with a long name";
        let (_, canvas) = painted(mouse(name).number(2));

        let texts = texts(&canvas);
        let [(cut, left, _), (number, right, _)] = texts[..] else {
            panic!("a name and a number: {texts:?}");
        };
        assert_eq!((cut, number), (name, "(2)"));
        let FontSizes { caption, .. } = Theme::dark().font_sizes;
        assert_eq!(right.width, 3.0 * caption / 2.0, "all of the number");
        assert_eq!(right.right(), WIDTH - PADDING_X);
        assert_eq!(left.x, PADDING_X);
        assert_eq!(right.x - left.right(), Theme::dark().spacing.xs);
    }

    #[test]
    fn nav_item_texts_stay_inside_the_item() {
        let long = "A name with far more letters than there is room for";
        for item in [
            mouse(long).state(BarState::new(long)),
            mouse(long).number(10).state(BarState::new(long)),
        ] {
            for (_, rect, _) in texts(&painted(item).1) {
                assert!(rect.x >= PADDING_X && rect.right() <= WIDTH - PADDING_X);
            }
        }
    }

    #[test]
    fn nav_item_focus_ring_follows_the_corners_of_the_item() {
        let theme = Theme::dark();
        let (element, _) = render(mouse("Mouse"), Size::new(WIDTH, 78.0), None);
        let mut canvas = RecordingCanvas::new();

        element.paint_focus(&mut canvas, &theme);

        let mut expected = RecordingCanvas::new();
        let (rect, color) = (element.rect(), theme.colors.focus);
        paint_outer_ring(rect, theme.radii.large, color, &mut expected, &theme);
        assert_eq!(canvas.calls(), expected.calls());
    }

    #[test]
    fn nav_item_click_sends_message_from_edge_to_edge() {
        let (element, _) = render(mouse("Mouse"), Size::new(WIDTH, 78.0), None);

        for x in [1.0, 40.0, 79.0] {
            assert_eq!(message_at(&element, Point::new(x, 40.0)), Some(1));
        }
    }
}
