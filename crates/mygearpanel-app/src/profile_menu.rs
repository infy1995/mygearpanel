//! The profiles of a device in the head of its page, with a menu that adds and deletes
//! them. Up to three are chosen by the numbers beside it, more in the menu itself.
//!
//! It gets the profiles as their names and asks for no kind of device. Only the question
//! speaks of a keyboard (`keyboard_profiles_stay`), as no other kind has profiles.

use mygearpanel_i18n::Strings;
use mygearpanel_ui::widget::{Button, Choices, Label, Menu, MenuItem};
use mygearpanel_ui::{Element, Glyph, Space, TextRole};

use crate::app::{Msg, ProfileMenu};
use crate::profiles::{MAX_PROFILES, ProfileMsg};
use crate::setting_rows::{muted, titled_row};
use crate::settings_store::DeviceKey;

/// The most profiles that stand beside the menu as joined values; more are in it.
///
/// A test of the head in `mygearpanel-win/src/text.rs` builds the same control.
const MOST_JOINED: usize = 3;

/// The profiles of a device as its page shows them.
pub(crate) struct ProfileList {
    /// Their names, at least one, all different.
    pub names: Vec<String>,
    /// Index of the one in force.
    pub active: usize,
}

/// Returns the control of the `profiles` of the device `key`: the profiles joined and
/// "…" for the menu, or with many of them one button that names the one in force.
/// `open` says what the menu shows; nothing of it can be used unless it is `enabled`.
pub(crate) fn view(
    key: DeviceKey,
    profiles: &ProfileList,
    open: Option<ProfileMenu>,
    enabled: bool,
    strings: &Strings,
) -> Element<Msg> {
    let ProfileList { names, active } = profiles;
    let active = *active;
    let current = &names[active];
    let msg = |msg| Msg::Profile(key, msg);
    let is_long = names.len() > MOST_JOINED;
    let button = if is_long {
        Button::secondary((strings.profile_named)(current)).chevron()
    } else {
        Button::square(Glyph::MORE)
    };
    let toggle = msg(ProfileMsg::Open(open.is_none()));
    let mut menu = Menu::new(button, open.is_some(), toggle).enabled(enabled);
    if is_long {
        for (index, name) in names.iter().enumerate() {
            let item = MenuItem::new(
                (strings.profile_named)(name),
                msg(ProfileMsg::Choose(index)),
            );
            menu = menu.item(item.selected(index == active));
        }
        menu = menu.line();
    }
    let can_add = names.len() < MAX_PROFILES;
    let note = if can_add {
        (strings.copy_of_profile)(current)
    } else {
        (strings.count_of)(names.len(), MAX_PROFILES)
    };
    let add = MenuItem::new(strings.add_profile, msg(ProfileMsg::Add));
    let delete = MenuItem::new(
        (strings.delete_profile)(current),
        msg(ProfileMsg::AskDelete(true)),
    );
    menu = menu
        .item(add.note(note).enabled(can_add))
        .item(delete.enabled(names.len() > 1));
    if open == Some(ProfileMenu::AskDelete) {
        let texts = Element::column(vec![
            Label::new((strings.ask_delete_profile)(current)).into(),
            muted(strings.keyboard_profiles_stay),
        ]);
        let answer = |text, what| Button::secondary(text).on_click(msg(what));
        menu = menu.question(
            (key, active),
            texts.spacing(Space::Xs),
            answer(strings.cancel, ProfileMsg::AskDelete(false)),
            answer(strings.delete, ProfileMsg::Delete(active)),
        );
    }
    if is_long {
        return titled_row(vec![menu.into()]);
    }
    // "…" says nothing to a screen reader.
    let menu = Element::from(menu).told(strings.profile_options);
    let options = names
        .iter()
        .enumerate()
        .map(|(index, name)| (name.clone(), msg(ProfileMsg::Choose(index))));
    titled_row(vec![
        Label::new(strings.profile).role(TextRole::Muted).into(),
        Choices::new(options, active).enabled(enabled).into(),
        menu,
    ])
    .told_group(strings.profile)
}
