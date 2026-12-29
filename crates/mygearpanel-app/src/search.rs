//! Finding a name by a part of it, typed on any keyboard.

/// Tells whether `typed` is a part of `name`. The case, the accents and spaces around
/// it do not matter, so "snieg" finds "Śnieg". Nothing typed finds every name.
pub(crate) fn finds(name: &str, typed: &str) -> bool {
    folded(name).contains(folded(typed).trim())
}

/// Returns `text` in small letters without accents.
fn folded(text: &str) -> String {
    text.to_lowercase().chars().map(without_accent).collect()
}

/// Returns the letter that is typed for the small letter `letter` without its accent.
/// Has the letters of the languages of the app.
const fn without_accent(letter: char) -> char {
    match letter {
        'ą' => 'a',
        'ć' => 'c',
        'ę' => 'e',
        'ł' => 'l',
        'ń' => 'n',
        'ó' => 'o',
        'ś' => 's',
        'ź' | 'ż' => 'z',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_devices::ONIONITE_LIGHT;
    use mygearpanel_i18n::Language;

    use super::*;
    use crate::effects::EffectKind;
    use crate::{keyboard_page, stored_light_page};

    #[test]
    fn name_is_found_without_its_accents_and_in_any_case() {
        assert!(finds("Śnieg", "snieg"));
        assert!(finds("Dwa słupy", "SLUP"));
        assert!(finds("Wzdłuż rzędu", " wzdluz "));
        assert!(finds("Śnieg", "Śn"));
        assert!(finds("Śnieg", ""));
        assert!(!finds("Śnieg", "xyz"));
    }

    #[test]
    fn every_effect_name_can_be_typed_without_accents() {
        for strings in Language::ALL.map(Language::strings) {
            let controlled = EffectKind::ALL.map(|kind| keyboard_page::effect_name(kind, strings));
            let stored = ONIONITE_LIGHT.effects.iter().map(|options| options.effect);
            let stored = stored.map(|effect| stored_light_page::effect_name(effect, strings));
            for name in controlled.into_iter().chain(stored) {
                assert!(folded(name).is_ascii(), "{name}: add its letters");
            }
        }
    }
}
