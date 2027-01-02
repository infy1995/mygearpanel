//! Texts of the MyGearPanel user interface in every supported language.
//!
//! Every text the user sees is a field of [`Strings`]. Each language is one
//! `const Strings` value in its own file (`en.rs`, `pl.rs`), so a text that
//! is missing in one language is a compile error, not a blank label at run
//! time. There are no translation files to load and no dependencies.
//!
//! Plain texts are `&'static str`; texts that contain a value are functions
//! that format it, so each language can put the value where its grammar
//! wants it and pick the right plural form ([`Language::plural`]).
//!
//! # Examples
//!
//! ```
//! use mygearpanel_i18n::Language;
//!
//! let language = Language::from_tag("pl-PL").unwrap_or_default();
//!
//! assert_eq!(language, Language::Polish);
//! assert_eq!(language.strings().desk, "Biurko");
//! ```

#![forbid(unsafe_code)]

mod en;
mod pl;
mod strings;

pub use strings::Strings;

/// A language the user interface is translated to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Language {
    /// English, the source of every text and the fallback.
    #[default]
    English,
    /// Polish.
    Polish,
}

impl Language {
    /// Every supported language, sorted by its own name.
    pub const ALL: [Self; 2] = [Self::English, Self::Polish];

    /// Parses a BCP 47 language tag such as `pl-PL`, `en_US` or `PL`.
    ///
    /// Only the primary subtag (the part before `-` or `_`) counts, without
    /// regard to case. Returns `None` for a language without translation;
    /// callers then fall back to [`Language::default`].
    #[must_use]
    pub fn from_tag(tag: &str) -> Option<Self> {
        let primary = tag.split(['-', '_']).next()?;
        Self::ALL
            .into_iter()
            .find(|language| language.tag().eq_ignore_ascii_case(primary))
    }

    /// Returns the primary BCP 47 subtag, e.g. `pl`.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Polish => "pl",
        }
    }

    /// Returns the name of the language in the language itself, e.g.
    /// "Polski", as shown in a language picker.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Polish => "Polski",
        }
    }

    /// Returns every text of the user interface in this language.
    #[must_use]
    pub const fn strings(self) -> &'static Strings {
        match self {
            Self::English => &en::EN,
            Self::Polish => &pl::PL,
        }
    }

    /// Returns which plural form this language uses for `count` things.
    ///
    /// English: 1 is [`PluralCategory::One`], everything else
    /// [`PluralCategory::Other`]. Polish: 1 is `One`; numbers ending in 2, 3
    /// or 4, except 12, 13 and 14, are `Few` (2 godziny, 22 godziny); the rest
    /// is `Many` (5 godzin, 12 godzin).
    #[must_use]
    pub const fn plural(self, count: u64) -> PluralCategory {
        if count == 1 {
            return PluralCategory::One;
        }
        match self {
            Self::English => PluralCategory::Other,
            Self::Polish if matches!(count % 10, 2..=4) && !matches!(count % 100, 12..=14) => {
                PluralCategory::Few
            }
            Self::Polish => PluralCategory::Many,
        }
    }
}

/// The plural form of a word, named as in Unicode CLDR.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluralCategory {
    /// One thing: "1 hour", "1 godzina".
    One,
    /// A few things (Polish): "2 godziny".
    Few,
    /// Many things (Polish): "5 godzin".
    Many,
    /// Any other count (English): "0 hours", "2 hours".
    Other,
}

/// Returns `tenths` as a number with a sign and at most one place after
/// `separator`, e.g. "+3.5".
fn gain(tenths: i32, separator: char) -> String {
    let sign = match tenths.signum() {
        1 => "+",
        -1 => "-",
        _ => "",
    };
    format!("{sign}{}", decimal(tenths.unsigned_abs(), separator))
}

/// Returns `hertz` as people write it on an equalizer, e.g. "250" or "1.6k".
fn frequency(hertz: u16, separator: char) -> String {
    if hertz < 1000 {
        return hertz.to_string();
    }
    format!("{}k", decimal(u32::from(hertz) / 100, separator))
}

/// Returns `tenths` with one place after `separator`, or none for a whole
/// number.
fn decimal(tenths: u32, separator: char) -> String {
    match tenths % 10 {
        0 => (tenths / 10).to_string(),
        rest => format!("{}{separator}{rest}", tenths / 10),
    }
}

/// Returns `millis` in seconds: with two places after `separator`, from ten seconds on
/// with at most one.
fn seconds(millis: u32, separator: char) -> String {
    let hundredths = millis.saturating_add(5) / 10;
    if hundredths < 1000 {
        return format!("{}{separator}{:02}", hundredths / 100, hundredths % 100);
    }
    decimal(millis.saturating_add(50) / 100, separator)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_get_shorter_as_the_time_gets_longer() {
        for (millis, expected) in [
            (0, "0,00"),
            (30, "0,03"),
            (574, "0,57"),
            (9_994, "9,99"),
            (9_995, "10"),
            (12_345, "12,3"),
            (245_000, "245"),
        ] {
            assert_eq!(seconds(millis, ','), expected);
        }
    }

    #[test]
    fn language_from_tag_reads_primary_subtag() {
        for (tag, expected) in [
            ("pl-PL", Some(Language::Polish)),
            ("PL", Some(Language::Polish)),
            ("en_US", Some(Language::English)),
            ("en-GB", Some(Language::English)),
            ("de-DE", None),
            ("", None),
        ] {
            let language = Language::from_tag(tag);

            assert_eq!(language, expected, "tag {tag:?}");
        }
    }

    #[test]
    fn language_tag_parses_back() {
        for language in Language::ALL {
            let parsed = Language::from_tag(language.tag());

            assert_eq!(parsed, Some(language));
        }
    }

    #[test]
    fn macro_help_quotes_the_name_of_the_way_to_play_it_explains() {
        for language in Language::ALL {
            let strings = language.strings();
            let quoted = match language {
                Language::English => format!("“{}”", strings.macro_hold),
                Language::Polish => format!("„{}”", strings.macro_hold),
            };

            assert!(strings.macro_hold_help.contains(&quoted), "{language:?}");
        }
    }

    #[test]
    fn language_default_is_english() {
        assert_eq!(Language::default(), Language::English);
    }

    #[test]
    fn language_strings_differ_per_language() {
        let english = Language::English.strings();
        let polish = Language::Polish.strings();

        assert_ne!(english.about, polish.about);
    }

    /// Asserts that every text of `texts` is there and differs between the
    /// languages.
    fn assert_translated(texts: fn(&Strings) -> Vec<&'static str>) {
        let english = texts(Language::English.strings());
        let polish = texts(Language::Polish.strings());

        for (english, polish) in english.into_iter().zip(polish) {
            assert!(!english.is_empty() && !polish.is_empty());
            assert_ne!(english, polish);
        }
    }

    #[test]
    fn some_themes_are_called_the_same_in_every_language() {
        for language in Language::ALL {
            let strings = language.strings();
            assert_eq!((strings.theme_ocean, strings.theme_neon), ("Ocean", "Neon"));
        }
    }

    #[test]
    fn snap_tap_is_not_translated() {
        for language in Language::ALL {
            let strings = language.strings();
            assert_eq!(strings.snap_tap, "Snap Tap");
            assert_eq!(strings.snap_tap_title, "Snap Tap (SOCD)");
            for text in [
                strings.function_snap_tap,
                strings.setting_snap_tap,
                strings.snap_tap_help,
                strings.both_keys_arrive,
                strings.stored_keys_snap_tap_hint,
                strings.open_snap_tap,
                strings.pairs_may_stay_off,
            ] {
                assert!(text.contains("Snap Tap"), "{text}");
            }
        }
    }

    #[test]
    fn short_names_of_computer_parts_are_the_same_in_both_languages() {
        for language in [Language::English, Language::Polish] {
            let strings = language.strings();
            assert_eq!(strings.oled_metric_cpu_load, "CPU");
            assert_eq!(strings.oled_metric_ram, "RAM");
            assert_eq!(strings.oled_metric_gpu_temp, "GPU");
        }
    }

    #[test]
    fn gradient_is_the_same_word_in_both_languages() {
        for language in [Language::English, Language::Polish] {
            assert_eq!(language.strings().effect_gradient, "Gradient");
        }
    }

    #[test]
    fn strings_pl_and_en_say_why_the_app_does_not_run() {
        assert_translated(|strings| vec![strings.runs_as_administrator]);
        for language in Language::ALL {
            let text = (language.strings().cannot_run)("no window");
            assert!(text.ends_with(":\nno window"), "{text}");
        }
    }

    #[test]
    fn strings_pl_and_en_have_key_texts() {
        assert_translated(|strings| {
            [
                strings.settings_source,
                strings.keyboard_memory,
                strings.mouse_memory,
                strings.settings_source_hint,
                strings.source_keys_hint,
                strings.memory_lights,
                strings.memory_one_color,
                strings.memory_keys,
                strings.memory_mouse,
                strings.g_hub_keeps_mouse,
                strings.control_from_app,
                strings.first_control,
                strings.first_control_lights,
                strings.use_keyboard_memory,
                strings.use_mouse_memory,
                strings.profile,
                strings.add_profile,
                strings.keyboard_profiles_stay,
                strings.delete,
                strings.keys,
                strings.wheel_volume,
                strings.wheel_tracks,
                strings.wheel_scroll,
                strings.wheel_scroll_sideways,
                strings.wheel_zoom,
                strings.wheel_nothing,
                strings.g_keys,
                strings.keys_hint,
                strings.pick_a_key,
                strings.keys_cannot_change,
                strings.choose_key_hint,
                strings.key_cannot_be_chosen,
                strings.key_is_fixed,
                strings.key_as_usual,
                strings.key_default,
                strings.key_or_shortcut,
                strings.key_media,
                strings.key_keyboard,
                strings.press_modifiers,
                strings.press_key,
                strings.wheel_turning,
                strings.wheel_pressing,
                strings.key_macro,
                strings.macro_is_empty,
                strings.record,
                strings.stop_recording,
                strings.recording_hint,
                strings.macro_recording,
                strings.macro_play,
                strings.macro_playback,
                strings.macro_once,
                strings.macro_while_held,
                strings.macro_until_pressed,
                strings.macro_hold,
                strings.macro_times,
                strings.macro_hold_help,
                strings.macro_times_help,
                strings.macro_games_help,
                strings.macro_pauses,
                strings.macro_pauses_recorded,
                strings.macro_pauses_fixed,
                strings.macro_pick_hint,
                strings.macro_remove_hint,
                strings.macro_held,
                strings.macro_pause_after,
                strings.macro_remove,
                strings.choose_key,
                strings.cancel,
            ]
            .to_vec()
        });
    }

    #[test]
    fn strings_pl_and_en_have_texts_of_stored_macros() {
        assert_translated(|strings| {
            [
                strings.macro_space,
                strings.save_macro,
                strings.macro_not_saved,
                strings.macros_saving,
                strings.macros_finishing,
                strings.macros_removing,
                strings.macro_too_long,
                strings.macros_are_full,
                strings.macro_without_keys,
                strings.recording_was_full,
                strings.recording_was_long,
                strings.recording_lost_window,
                strings.recording_was_left,
                strings.macro_not_stored,
                strings.macros_not_changed,
                strings.macro_unknown_key,
                strings.macro_no_copy,
                strings.key_does_nothing_now,
                strings.macro_is_missing,
                strings.missing_macro_plays_all,
                strings.save_macro_again,
                strings.record_macro_again,
                strings.foreign_macro,
                strings.foreign_macros,
                strings.foreign_macros_text,
                strings.remove_all_macros,
                strings.ask_remove_macros,
                strings.remove_for_good,
                strings.macros_unreadable,
                strings.macros_unreadable_text,
                strings.macros_not_read,
                strings.macros_read_when_back,
                strings.macros_unfinished,
                strings.macros_unfinished_text,
                strings.finish_macros,
                strings.removal_unfinished_text,
                strings.finish_removal,
                strings.macros_unclear_text,
                strings.keys_wait_for_macros,
                strings.stored_macro_help,
                strings.macro_draft_help,
                strings.macro_stops_help,
                strings.macro_keys_help,
            ]
            .into()
        });
    }

    #[test]
    fn strings_pl_and_en_have_the_texts_of_the_key_test() {
        assert_translated(|strings| {
            vec![
                strings.key_test,
                strings.key_test_hint,
                strings.start_key_test,
                strings.end_key_test,
                strings.key_test_how,
                strings.key_test_how_with_roller,
                strings.key_test_paused,
                strings.no_double_presses,
                strings.no_key_typed_twice,
                strings.key_tested,
                strings.key_typed_twice,
                strings.key_cannot_be_tested,
                strings.key_not_seen,
                strings.key_tested_by_signal,
                strings.turn_right,
                strings.turn_left,
                strings.turn_press,
                strings.turn_quieter,
                strings.turn_louder,
                strings.turn_how,
                strings.roller_quiet_first,
                strings.turn_jumps_heard,
                strings.key_test_wheel_help,
                strings.key_test_untried_help,
                strings.key_test_roller_help,
                strings.key_test_play_help,
                strings.key_test_help,
                strings.key_test_debounce_help,
            ]
        });
    }

    #[test]
    fn strings_pl_and_en_have_key_function_and_light_texts() {
        assert_translated(|strings| {
            [
                strings.volume_up,
                strings.volume_down,
                strings.play_pause,
                strings.previous_track,
                strings.next_track,
                strings.next_profile,
                strings.shortcut_lock,
                strings.shortcut_lock_what,
                strings.shortcut_lock_hint,
                strings.windows_key,
                strings.group_letters,
                strings.group_arrows,
                strings.group_function_keys,
                strings.group_digits,
                strings.group_edge,
                strings.key_colors_hint,
                strings.whole_keyboard,
                strings.several_colors,
                strings.effect,
                strings.effect_static,
                strings.effect_breathing,
                strings.effect_color_cycle,
                strings.effect_wave,
                strings.effect_key_glow,
                strings.effect_ripple,
                strings.effect_rain,
                strings.effect_sweep,
                strings.effect_spiral,
                strings.effect_twinkle,
                strings.effect_fire,
                strings.effect_aurora,
                strings.effect_heat_map,
                strings.effect_sparks,
                strings.effect_music,
                strings.effect_static_hint,
                strings.effect_breathing_hint,
                strings.effect_color_cycle_hint,
                strings.effect_wave_hint,
                strings.effect_key_glow_hint,
                strings.effect_ripple_hint,
                strings.effect_rain_hint,
                strings.effect_sweep_hint,
                strings.effect_spiral_hint,
                strings.effect_twinkle_hint,
                strings.effect_fire_hint,
                strings.effect_aurora_hint,
                strings.effect_gradient_hint,
                strings.effect_heat_map_hint,
                strings.effect_sparks_hint,
                strings.effect_music_hint,
                strings.follows_keys_hint,
                strings.typed_keys_hint,
                strings.effects_hint,
                strings.effect_speed,
                strings.speed_slow,
                strings.speed_normal,
                strings.speed_fast,
                strings.effect_direction,
                strings.direction_right,
                strings.direction_left,
                strings.direction_up,
                strings.direction_down,
                strings.effect_colors,
                strings.wave_rainbow,
                strings.wave_two_colors,
                strings.color_to_change,
                strings.effect_color,
                strings.effect_second_color,
                strings.color_of_rare_keys,
                strings.color_of_frequent_keys,
                strings.color_of_bar_bottom,
                strings.color_of_bar_top,
                strings.edge_lights,
                strings.edge_own_colors,
                strings.edge_like_keys,
                strings.indicators,
                strings.indicators_hint,
                strings.part_profile,
                strings.part_wheel_ring,
                strings.part_lock,
                strings.part_calculator,
                strings.part_mute,
                strings.part_previous,
                strings.part_play,
                strings.part_next,
                strings.deselect,
                strings.undo,
            ]
            .to_vec()
        });
    }

    #[test]
    fn strings_pl_and_en_have_texts_of_stored_effects() {
        assert_translated(|strings| {
            [
                strings.effect_stars,
                strings.effect_snow,
                strings.effect_tilt,
                strings.effect_fountain,
                strings.effect_curtain,
                strings.effect_rotating,
                strings.effect_pulsating,
                strings.effect_flowing,
                strings.effect_shuttle,
                strings.effect_colorful,
                strings.effect_key_light,
                strings.effect_key_dark,
                strings.effect_along_row,
                strings.effect_two_bars,
                strings.stored_static_hint,
                strings.stored_wave_hint,
                strings.stored_breathing_hint,
                strings.stored_color_cycle_hint,
                strings.stored_stars_hint,
                strings.stored_snow_hint,
                strings.stored_tilt_hint,
                strings.stored_fountain_hint,
                strings.stored_curtain_hint,
                strings.stored_rotating_hint,
                strings.stored_pulsating_hint,
                strings.stored_flowing_hint,
                strings.stored_shuttle_hint,
                strings.stored_colorful_hint,
                strings.stored_key_light_hint,
                strings.stored_key_dark_hint,
                strings.stored_rings_hint,
                strings.stored_along_row_hint,
                strings.stored_two_bars_hint,
                strings.stored_runs_hint,
                strings.stored_example_hint,
                strings.stored_effects_hint,
                strings.stored_color_unknown,
                strings.stored_key_colors,
                strings.stored_shows_nothing,
                strings.stored_shows_unknown,
                strings.stored_colors_wait,
                strings.stored_no_colors,
                strings.stored_color_lost,
                strings.turn_on,
                strings.stored_light_unknown,
                strings.stored_one_color,
                strings.take_color,
                strings.take_color_hint,
                strings.clear_own_keys,
                strings.changes_all_keys,
                strings.blend_add,
                strings.blend_remove,
                strings.blend_across,
                strings.blend_down,
                strings.blend_diagonal,
                strings.blend_from_middle,
                strings.theme_sunset,
                strings.theme_forest,
                strings.theme_lava,
                strings.theme_own,
                strings.direction_counterclockwise,
                strings.direction_clockwise,
            ]
            .to_vec()
        });
    }

    #[test]
    fn strings_pl_and_en_ask_about_a_profile_by_its_name() {
        let question = |language: Language| (language.strings().ask_delete_profile)("2");

        assert_eq!(
            question(Language::English),
            "Delete profile 2? Its colors, keys and macros are gone for good."
        );
        assert_eq!(
            question(Language::Polish),
            "Usunąć profil 2? Jego kolory, klawisze i makra znikną na zawsze."
        );
    }

    #[test]
    fn strings_pl_and_en_have_texts_of_the_bar() {
        assert_translated(|strings| {
            vec![
                strings.desk,
                strings.mouse,
                strings.keyboard,
                strings.headset,
                strings.settings,
                strings.bar_error,
                strings.bar_in_use,
                strings.bar_restarting,
                strings.bar_offline,
                strings.bar_wireless,
                strings.microphone_is_muted,
            ]
        });
        let [english, polish] = [Language::English, Language::Polish].map(Language::strings);
        assert_ne!((english.open_device)("K100"), (polish.open_device)("K100"));
        assert_ne!(
            (english.low_battery_badge)(15),
            (polish.low_battery_badge)(15)
        );
    }

    #[test]
    fn strings_pl_and_en_have_mouse_texts() {
        let texts = |strings: &Strings| {
            [
                strings.searching_devices,
                strings.not_connected,
                strings.restarting,
                strings.not_connected_hint,
                strings.buttons_left_out,
                strings.dpi_separate_xy,
                strings.lift_off,
                strings.lift_off_hint,
                strings.lift_off_auto_hint,
                strings.lift_off_low,
                strings.lift_off_medium,
                strings.lift_off_high,
                strings.rates_depend,
                strings.polling_rate_battery_hint,
                strings.connection,
                strings.firmware_and_connection,
                strings.receiver,
                strings.connection_wireless,
                strings.connection_cable,
                strings.g_hub_running,
                strings.steelseries_gg_running,
                strings.turtle_beach_swarm_running,
                strings.icue_running,
                strings.connect_keyboard,
                strings.keyboard_asleep,
                strings.keyboard_on_bluetooth,
                strings.charging_not_told,
                strings.values_kept_by_keyboard,
                strings.keyboard_rate_hint,
                strings.high_rate_hint,
                strings.sleep,
                strings.sleep_after,
                strings.sleep_help,
                strings.sleep_never_hint,
                strings.setting_sleep,
                strings.setting_debounce,
                strings.setting_surface,
                strings.setting_switches,
                strings.setting_scroll_guard,
                strings.setting_stored_light,
                strings.setting_key_colors,
                strings.setting_snap_tap,
                strings.in_use,
                strings.dismiss,
                strings.failure_take_control,
                strings.failure_release_control,
                strings.failure_save,
                strings.failure_change_key,
                strings.reason_not_connected,
                strings.reason_timed_out,
                strings.reason_invalid_value,
                strings.reason_unsupported,
                strings.reason_protocol,
                strings.reason_transport,
                strings.reason_no_backup,
                strings.reason_changed_meanwhile,
                strings.save_no_location,
                strings.save_failed,
                strings.file_damaged,
                strings.file_unreadable,
                strings.worker_failed,
                strings.show_on_taskbar,
                strings.low_battery_level,
                strings.low_battery_level_hint,
                strings.background,
                strings.close_to_tray,
                strings.close_to_tray_hint,
                strings.supported_devices,
                strings.start_with_windows,
                strings.start_blocked,
                strings.open_startup_apps,
                strings.open_log_folder,
                strings.tray_open,
                strings.tray_exit,
                strings.low_battery_title,
                strings.exact_value,
                strings.values_kept_by_app,
            ]
        };
        let english = texts(Language::English.strings());
        let polish = texts(Language::Polish.strings());

        for (english, polish) in english.into_iter().zip(polish) {
            assert!(!english.is_empty() && !polish.is_empty());
            assert_ne!(english, polish);
        }
        let english = Language::English.strings();
        let polish = Language::Polish.strings();
        assert_ne!((english.failure_apply)("x"), (polish.failure_apply)("x"));
        assert_ne!(
            (english.battery_level)(85, true),
            (polish.battery_level)(85, true)
        );
        assert_ne!(
            (english.battery_not_connected)("x", 85),
            (polish.battery_not_connected)("x", 85)
        );
        assert_ne!((english.battery_last)(85), (polish.battery_last)(85));
        assert_ne!((english.tray_more)(2), (polish.tray_more)(2));
    }

    #[test]
    fn strings_pl_and_en_have_texts_of_surface_and_buttons() {
        let texts = |strings: &Strings| {
            [
                strings.surface,
                strings.surface_auto,
                strings.surface_gaming,
                strings.surface_standard,
                strings.surface_help,
                strings.stored_in_mouse,
                strings.main_buttons,
                strings.main_buttons_short,
                strings.switches_hybrid,
                strings.switches_optical,
                strings.switches_optical_short,
                strings.switches_help,
                strings.scroll_guard,
                strings.scroll_guard_time,
                strings.wheel_bhop,
                strings.scroll_guard_help,
            ]
        };
        let english = texts(Language::English.strings());
        let polish = texts(Language::Polish.strings());

        for (english, polish) in english.into_iter().zip(polish) {
            assert!(!english.is_empty() && !polish.is_empty());
            assert_ne!(english, polish);
        }
    }

    #[test]
    fn strings_pl_and_en_have_oled_texts() {
        let texts = |strings: &Strings| {
            [
                strings.oled_display,
                strings.oled_live_stats,
                strings.oled_refresh_interval,
                strings.oled_metrics,
                strings.oled_metric_clock,
                strings.oled_metric_battery,
                strings.oled_metric_now_playing,
                strings.oled_stay_light_hint,
            ]
        };
        let english = texts(Language::English.strings());
        let polish = texts(Language::Polish.strings());

        for (english, polish) in english.into_iter().zip(polish) {
            assert!(!english.is_empty() && !polish.is_empty());
            assert_ne!(english, polish);
        }
    }

    #[test]
    fn strings_pl_and_en_have_lights_control_texts() {
        let texts = |strings: &Strings| {
            [
                strings.settings_source_hint,
                strings.source_keys_hint,
                strings.effects_hint,
                strings.effects_lights_hint,
            ]
        };
        let english = texts(Language::English.strings());
        let polish = texts(Language::Polish.strings());

        for (english, polish) in english.into_iter().zip(polish) {
            assert!(!english.is_empty() && !polish.is_empty());
            assert_ne!(english, polish);
        }
    }

    #[test]
    fn strings_write_gains_and_frequencies_in_the_language() {
        let english = Language::English.strings();
        let polish = Language::Polish.strings();

        let gains = [-90, -11, -5, 0, 35, 60].map(english.gain);
        assert_eq!(gains, ["-9", "-1.1", "-0.5", "0", "+3.5", "+6"]);
        let frequencies = [32, 630, 1000, 1600, 16000].map(english.frequency);
        assert_eq!(frequencies, ["32", "630", "1k", "1.6k", "16k"]);
        assert_eq!((polish.gain)(35), "+3,5");
        assert_eq!((polish.frequency)(1600), "1,6k");
    }

    #[test]
    fn strings_pl_and_en_have_headset_texts() {
        let texts = |strings: &Strings| {
            [
                strings.turn_on_headset,
                strings.not_answering,
                strings.press_any_key,
                strings.move_mouse,
                strings.switch_on_headset,
                strings.headset_silent,
                strings.values_kept_by_headset,
                strings.connection_and_settings,
                strings.sound,
                strings.microphone,
                strings.controls,
                strings.device,
                strings.noise_cancellation,
                strings.noise_cancellation_level,
                strings.noise_cancellation_hint,
                strings.hearing_boost,
                strings.hearing_boost_hint,
                strings.hearing_boost_footsteps,
                strings.hearing_boost_gunshots,
                strings.hearing_boost_legacy,
                strings.hearing_boost_level,
                strings.mic_sensitivity,
                strings.mic_monitoring,
                strings.mic_monitoring_short,
                strings.mic_monitoring_hint,
                strings.noise_gate,
                strings.noise_gate_short,
                strings.noise_gate_level,
                strings.noise_gate_hint,
                strings.wheel,
                strings.wheel_game_chat,
                strings.wheel_bass,
                strings.wheel_treble,
                strings.wheel_help,
                strings.button,
                strings.button_help,
                strings.auto_shut_off,
                strings.auto_shut_off_never,
                strings.wake_on_motion,
                strings.hub_lights,
                strings.spare_battery,
                strings.in_charging_hub,
                strings.no_spare_battery,
                strings.hub_light_first,
                strings.hub_light_second,
                strings.mic_muted,
                strings.equalizer,
                strings.equalizer_short,
                strings.preset_bass,
                strings.preset_bass_and_treble,
                strings.preset_vocal,
                strings.preset_full,
                strings.preset_clear,
                strings.preset_smooth,
                strings.preset_custom,
                strings.setting_auto_shut_off,
                strings.setting_wake_on_motion,
                strings.setting_mic_sensitivity,
                strings.setting_mic_monitoring,
                strings.setting_noise_gate,
                strings.setting_hearing_boost,
                strings.setting_noise_cancellation,
                strings.setting_wheel,
                strings.setting_button,
                strings.setting_equalizer,
                strings.setting_hub_lights,
            ]
        };
        let english = texts(Language::English.strings());
        let polish = texts(Language::Polish.strings());

        for (english, polish) in english.into_iter().zip(polish) {
            assert!(!english.is_empty() && !polish.is_empty());
            assert_ne!(english, polish);
        }
    }

    #[test]
    fn plural_english_has_one_and_other() {
        for (count, expected) in [
            (0, PluralCategory::Other),
            (1, PluralCategory::One),
            (2, PluralCategory::Other),
            (5, PluralCategory::Other),
            (101, PluralCategory::Other),
        ] {
            let category = Language::English.plural(count);

            assert_eq!(category, expected, "count {count}");
        }
    }

    #[test]
    fn plural_polish_has_one_few_and_many() {
        for (count, expected) in [
            (0, PluralCategory::Many),
            (1, PluralCategory::One),
            (2, PluralCategory::Few),
            (4, PluralCategory::Few),
            (5, PluralCategory::Many),
            (12, PluralCategory::Many),
            (14, PluralCategory::Many),
            (22, PluralCategory::Few),
            (25, PluralCategory::Many),
            (101, PluralCategory::Many),
            (112, PluralCategory::Many),
        ] {
            let category = Language::Polish.plural(count);

            assert_eq!(category, expected, "count {count}");
        }
    }
}
