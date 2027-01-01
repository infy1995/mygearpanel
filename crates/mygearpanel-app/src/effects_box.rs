//! The lighting effects of a keyboard, at first in at most three rows of tiles, whatever
//! their number. With more of them a filter and a search stand above, and a button below shows
//! the rest. The page scrolls then, never the box, which would catch the wheel.

use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{Button, Choices, Icon, IconTone, TextField, Tile, TileMap, Tiles};
use mygearpanel_ui::{Element, Glyph, Length, Space, Typing};

use crate::app::Msg;
use crate::search::finds;
use crate::setting_rows::{HeldKey, centered, muted};

/// Effects in one row, at every width.
const EFFECT_COLUMNS: usize = 4;

/// Effects that are shown at first: three full rows.
const FIRST: usize = 3 * EFFECT_COLUMNS;

/// The widest the search gets, in DIPs.
const SEARCH_WIDTH: f32 = 320.0;

/// The longest text to search for, in characters.
const MAX_TEXT: usize = 24;

/// What drives an effect. The filter offers only the groups that the effects have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectGroup {
    /// Nothing: it runs by itself or stands still.
    Own,
    /// The keys that are pressed.
    Keys,
    /// The sound of the computer.
    Sound,
}

impl EffectGroup {
    const ALL: [Self; 3] = [Self::Own, Self::Keys, Self::Sound];

    /// Returns the sign on the tiles of the group.
    pub(crate) const fn sign(self) -> Glyph {
        match self {
            Self::Own => Glyph::INFO,
            Self::Keys => Glyph::KEYBOARD,
            Self::Sound => Glyph::MUSIC,
        }
    }

    const fn name(self, strings: &Strings) -> &'static str {
        match self {
            Self::Own => strings.effects_own,
            Self::Keys => strings.effects_keys,
            Self::Sound => strings.effects_sound,
        }
    }
}

/// Which effects the box shows. The app starts it anew when the page, the tab or
/// the device changes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct EffectFilter {
    /// The group they are of; `None` for all.
    group: Option<EffectGroup>,
    /// What their names contain.
    text: String,
    /// Whether all that it lets through are shown, not only the first rows.
    shows_all: bool,
}

/// What the user does with the filter of the effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectsMsg {
    /// Show only the effects of this group, or all.
    Show(Option<EffectGroup>),
    /// Change the text to search for.
    Type(Typing),
    /// Show all effects, or only the first rows.
    ShowAll(bool),
}

impl EffectFilter {
    /// Does what `msg` says.
    pub fn update(&mut self, msg: EffectsMsg) {
        match msg {
            EffectsMsg::Show(group) => self.group = group,
            EffectsMsg::Type(typing) => typing.apply(&mut self.text, MAX_TEXT),
            EffectsMsg::ShowAll(on) => self.shows_all = on,
        }
    }

    /// Tells whether the effect `name` of `group` is shown.
    fn shows(&self, name: &str, group: EffectGroup) -> bool {
        self.group.is_none_or(|shown| shown == group) && finds(name, &self.text)
    }
}

/// One effect in the box.
pub(crate) struct ShownEffect {
    pub name: &'static str,
    pub group: EffectGroup,
    pub tile: Tile<Msg>,
    /// Chooses it.
    pub msg: Msg,
}

/// The box with the effects of a keyboard.
pub(crate) struct EffectsBox<'a> {
    /// The drawing on the tiles, the whole keyboard, which shows the colors of each
    /// effect; `None` if they have an icon.
    pub map: Option<TileMap>,
    /// The name of the chosen effect.
    pub chosen: Option<&'static str>,
    pub filter: &'a EffectFilter,
    /// Whether an effect can be chosen now. The filter always works.
    pub enabled: bool,
    /// What a held key does.
    pub held: HeldKey,
    pub strings: &'a Strings,
}

impl EffectsBox<'_> {
    /// Returns the box with `effects`. While it has only the first rows it is as tall as
    /// without a filter, so filtering moves nothing below it.
    pub fn with(self, effects: Vec<ShownEffect>) -> Element<Msg> {
        if effects.len() <= FIRST {
            return self.tiles(effects);
        }
        let groups: Vec<_> = EffectGroup::ALL
            .into_iter()
            .filter(|&group| effects.iter().any(|effect| effect.group == group))
            .collect();
        let filter_row = self.filter_row(&groups);
        let count = effects.len();
        let names: Vec<_> = effects
            .iter()
            .take(FIRST)
            .map(|effect| effect.name)
            .collect();
        let mut shown = effects;
        shown.retain(|effect| self.filter.shows(effect.name, effect.group));
        if shown.len() > FIRST {
            return Element::column(vec![filter_row, self.rows(shown)]).spacing(Space::M);
        }
        let shown = if shown.is_empty() {
            self.nothing_found()
        } else {
            self.tiles(shown)
        };
        let first_rows = self.places(names, count);
        let shown = Element::column(vec![shown]).room_for(vec![first_rows]);
        Element::column(vec![filter_row, shown]).spacing(Space::M)
    }

    /// Returns what is as large as the first rows with the effects `names` and the button
    /// below them, without the colors.
    fn places(&self, names: Vec<&'static str>, count: usize) -> Element<Msg> {
        let effects = names.into_iter().map(|name| ShownEffect {
            name,
            group: EffectGroup::Own,
            tile: self.map.clone().map_or_else(
                || Tile::new(Glyph::LIGHTING, name),
                |map| Tile::map(map, Vec::new, name),
            ),
            msg: Msg::Effects(EffectsMsg::ShowAll(false)),
        });
        self.with_button(effects.collect(), count, false)
    }

    /// Returns the first rows of `effects`, which are more, or all if the user wants that.
    /// The chosen one is always there: it takes the last place if it comes later.
    fn rows(&self, mut effects: Vec<ShownEffect>) -> Element<Msg> {
        let count = effects.len();
        if !self.filter.shows_all {
            let mut later = effects.split_off(FIRST).into_iter();
            if let Some(chosen) = later.find(|effect| Some(effect.name) == self.chosen) {
                effects[FIRST - 1] = chosen;
            }
        }
        self.with_button(effects, count, self.filter.shows_all)
    }

    /// Returns `effects` with the button below them that shows all `count`, or fewer
    /// again if it `shows_all`.
    fn with_button(
        &self,
        effects: Vec<ShownEffect>,
        count: usize,
        shows_all: bool,
    ) -> Element<Msg> {
        let label = if shows_all {
            self.strings.effects_show_fewer.to_owned()
        } else {
            (self.strings.effects_show_all)(count)
        };
        let button = Button::secondary(label);
        let button = button.on_click(Msg::Effects(EffectsMsg::ShowAll(!shows_all)));
        let button = Element::from(button).key("all effects").once_per_press();
        let row = Element::row(vec![Element::spacer(), button, Element::spacer()]);
        Element::column(vec![self.tiles(effects), row]).spacing(Space::M)
    }

    /// Returns the note in the middle of the box that is empty.
    fn nothing_found(&self) -> Element<Msg> {
        let sign = Icon::new(Glyph::SEARCH).large().tone(IconTone::Muted);
        centered(vec![sign.into(), muted(self.strings.effects_none)]).height(Length::Fill)
    }

    /// Returns the tiles of `effects`.
    fn tiles(&self, effects: Vec<ShownEffect>) -> Element<Msg> {
        let chosen = effects
            .iter()
            .position(|effect| Some(effect.name) == self.chosen);
        let tiles = effects.into_iter().map(|effect| (effect.tile, effect.msg));
        let tiles = Tiles::new(tiles, EFFECT_COLUMNS, chosen.unwrap_or(usize::MAX));
        let tiles = self.held.tiles(tiles.enabled(self.enabled));
        Element::from(tiles).key(self.strings.effect)
    }

    /// Returns the row with the filter by `groups` and the search, which goes below the filter
    /// where it has too little room beside it.
    fn filter_row(&self, groups: &[EffectGroup]) -> Element<Msg> {
        let strings = self.strings;
        let options = groups
            .iter()
            .map(|&group| (group.name(strings), Some(group)));
        let options = std::iter::once((strings.effects_all, None)).chain(options);
        let selected = options
            .clone()
            .position(|(_, group)| group == self.filter.group);
        let options =
            options.map(|(name, group)| (name.to_owned(), Msg::Effects(EffectsMsg::Show(group))));
        let choices = Choices::new(options, selected.unwrap_or(usize::MAX));
        let search = TextField::new(
            self.filter.text.as_str(),
            strings.effects_search,
            |typing| Msg::Effects(EffectsMsg::Type(typing)),
        );
        let search = search.clear_named(strings.clear_text);
        let search = Element::from(search.sign(Glyph::SEARCH))
            .width(Length::Fill)
            .max_width_from_theme(|_| SEARCH_WIDTH);
        Element::wrapping_row(vec![choices.into(), search])
            .spacing(Space::M)
            .key("effect filter")
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_i18n::Language;
    use mygearpanel_ui::widget::HelpButton;
    use mygearpanel_ui::{RecordingCanvas, Rect, Size, Theme};

    use super::*;

    const NAMES: [&str; 13] = [
        "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m",
    ];

    /// Returns the box with the first `count` of the names, on tiles with an icon.
    fn shown(count: usize, filter: &EffectFilter) -> Element<Msg> {
        let effects = NAMES[..count].iter().map(|&name| {
            let help = HelpButton::new("", false, Msg::Effects(EffectsMsg::Show(None)));
            ShownEffect {
                name,
                group: EffectGroup::Own,
                tile: Tile::new(Glyph::LIGHTING, name).help(help),
                msg: Msg::Effects(EffectsMsg::Show(None)),
            }
        });
        let effects_box = EffectsBox {
            map: None,
            chosen: Some("a"),
            filter,
            enabled: true,
            held: HeldKey::MovesOnce,
            strings: Language::English.strings(),
        };
        effects_box.with(effects.collect())
    }

    #[test]
    fn effects_have_a_filter_only_above_three_rows_of_four() {
        let hint = Language::English.strings().effects_search;
        let has_filter = |count| {
            let mut canvas = RecordingCanvas::new();
            let mut shown = shown(count, &EffectFilter::default());
            let room = Rect::new(0.0, 0.0, 552.0, 900.0);
            shown.layout(room, &mut canvas, &Theme::dark());
            shown.paint(
                &mut canvas,
                &Theme::dark(),
                &mygearpanel_ui::element::Interaction::default(),
            );
            canvas.texts().contains(&hint)
        };

        assert!(!has_filter(12));
        assert!(has_filter(13));
    }

    #[test]
    fn box_without_drawings_keeps_its_height() {
        let height = |typed: &str| {
            let filter = EffectFilter {
                group: None,
                text: typed.to_owned(),
                shows_all: false,
            };
            let room = Size::new(552.0, f32::INFINITY);
            let mut text = RecordingCanvas::new();
            shown(13, &filter)
                .measure(room, &mut text, &Theme::dark())
                .height
        };

        let full = height("");
        assert_eq!([height("a"), height("xyz")], [full, full]);
    }

    #[test]
    fn search_takes_no_longer_text() {
        let mut filter = EffectFilter::default();
        for _ in 0..30 {
            filter.update(EffectsMsg::Type(Typing::Character('a')));
        }

        assert_eq!(filter.text.len(), MAX_TEXT);
    }
}
