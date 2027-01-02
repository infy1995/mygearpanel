//! The list of every text of the user interface.
//!
//! The doc comment of each field is written for translators: it says where
//! the text appears and gives the English original.

/// Every text of the user interface in one language.
///
/// Get the texts of a language with [`Language::strings`](crate::Language::strings).
/// A new text is a new field here, filled in every language in the same
/// change (CONTRIBUTING.md, "Translations").
#[derive(Debug)]
pub struct Strings {
    // Main page.
    /// The item in the bar at the left while no device is connected, at most 76 DIP wide:
    /// The page with all devices, first in the bar at the left, at most 76 DIP wide there, and
    /// in its head: "Desk".
    pub desk: &'static str,
    /// Hint of the drawing of a device on that page, which a click opens: "Open K100 RGB".
    pub open_device: fn(&str) -> String,
    /// A mouse in the bar at the left when its model has no short name, at most 76 DIP wide:
    /// "Mouse".
    pub mouse: &'static str,
    /// The same for a keyboard: "Keyboard".
    pub keyboard: &'static str,
    /// State of a connected device in the bar at the left, at most 76 DIP at 12 with a sign
    /// on each side: "Error". A change the user asked for failed, or reading, restoring or
    /// taking control failed for another reason than that the device is asleep or silent.
    pub bar_error: &'static str,
    /// State of a device that is left alone while the application of its vendor runs, in
    /// the bar at the left, at most 76 DIP at 12: "In use".
    pub bar_in_use: &'static str,
    /// State of a keyboard that restarts after a change of its polling rate, in the bar at
    /// the left, at most 76 DIP at 12: "Restarting".
    pub bar_restarting: &'static str,
    /// State of a device that is asleep, off or out of range, in the bar at the left, at
    /// most 76 DIP at 12: "Offline".
    pub bar_offline: &'static str,
    /// State of a device on a wireless receiver whose battery is not known, in the bar at
    /// the left, at most 76 DIP at 12: "Wireless".
    pub bar_wireless: &'static str,
    /// In the hint of a headset in the bar at the left, where a sign has no word:
    /// "Microphone muted".
    pub microphone_is_muted: &'static str,
    /// Title of the page without a device.
    pub connect_device: &'static str,
    /// Line below it: "A supported mouse, keyboard or headset shows up here by itself."
    pub no_devices_hint: &'static str,
    /// Button below it that opens the list of them in the browser: "Supported devices".
    pub supported_devices: &'static str,
    /// Title of the group with app information: "About".
    pub about: &'static str,
    /// What the app is, in the "About" group: "One lightweight app for the
    /// settings of your mouse, keyboard and headset, whatever the brand. Open
    /// source under GPL-3.0-or-later."
    pub about_description: &'static str,
    /// "Open log folder": the button in Settings that opens the folder of the
    /// diagnostic log.
    pub open_log_folder: &'static str,
    /// Title of the group with the language picker on the Settings page:
    /// "Language".
    pub language: &'static str,
    /// The page with the language, the update check and the app information,
    /// and the item in the bar at the left that opens it, at most 76 DIP wide: "Settings".
    pub settings: &'static str,
    /// Title of the update check section of the settings page: "Updates".
    pub updates: &'static str,

    // Devices and the mouse settings on the main page.
    /// Shown on the main page while the devices are looked for
    /// at start: "Searching for devices...".
    pub searching_devices: &'static str,
    /// Detail of a device that is asleep, off or out of range, in its hint in the bar at
    /// the left and under its title: "Not connected".
    pub not_connected: &'static str,
    /// In place of "Not connected" while a keyboard restarts after a change
    /// of its polling rate: "Restarting…".
    pub restarting: &'static str,
    /// The same place, for a device that is left alone while the application
    /// of its vendor runs: "In use by another program".
    pub in_use: &'static str,
    /// Note above the settings of a device that is not connected: "The
    /// device is asleep, off or out of range. These values are applied when
    /// it connects again."
    pub not_connected_hint: &'static str,
    /// Note above the settings of a mouse from whose memory the assignments of its buttons were
    /// not taken over: "Buttons use their factory functions. Your own are still stored in the
    /// mouse."
    pub buttons_left_out: &'static str,
    /// Battery level of a device, in its hint in the bar at the left and under its title,
    /// with whether it charges: "85%" or "85%, charging". The one that does not charge is
    /// in the bar too.
    pub battery_level: fn(u8, bool) -> String,
    /// Battery line of a device that is not connected, in the widget's
    /// tooltip and the tray icon's tooltip, with its name and the last
    /// level: "PRO X SUPERLIGHT 2: not connected, last 85%".
    pub battery_not_connected: fn(&str, u8) -> String,
    /// Level of a device that is not connected, after its state: "last 85%".
    pub battery_last: fn(u8) -> String,
    /// Badge beside the name of a device whose battery is low, in place of the level:
    /// "Low battery, 15%".
    pub low_battery_badge: fn(u8) -> String,
    /// The same as [`Self::low_battery_badge`], as a screen reader is told it.
    pub low_battery_told: fn(u8) -> String,
    /// In place of "Not connected" beside the name of a wireless keyboard, a wireless mouse or a
    /// headset on its own page, followed by what helps: "Not answering".
    pub not_answering: &'static str,
    /// What helps with a keyboard, after "Not answering · ": "press any key".
    pub press_any_key: &'static str,
    /// The same for a mouse: "move the mouse".
    pub move_mouse: &'static str,
    /// The same for a headset: "turn on the headset".
    pub switch_on_headset: &'static str,
    /// Explanation beside the name of a headset that is switched off:
    /// "Turn on the headset to change its settings."
    pub turn_on_headset: &'static str,
    /// The same for a headset with several transmitters: why it does not answer, and what
    /// helps. It cannot be told whether it is off or answers another computer.
    pub headset_silent: &'static str,
    /// Value of the row "Settings" in the tab "Device" of a headset that keeps its settings
    /// itself: "Stored in the headset".
    pub values_kept_by_headset: &'static str,
    /// Shown on the page of a keyboard that is not connected:
    /// "The keyboard is not connected."
    pub connect_keyboard: &'static str,
    /// Explanation beside the name of a wireless keyboard that does not answer. The app
    /// cannot tell why, so it names every reason: "The keyboard does not
    /// answer: it is asleep, off, out of range, unplugged or on another
    /// connection. Press any key or check its switch."
    pub keyboard_asleep: &'static str,
    /// Shown above the settings of a keyboard that is on Bluetooth, where they can be
    /// neither read nor changed: "Connect the cable or the receiver to change
    /// settings. What the keyboard has stored keeps working."
    pub keyboard_on_bluetooth: &'static str,
    /// Shown above the battery of a keyboard that is on Bluetooth: "On Bluetooth the
    /// keyboard does not tell whether it charges. The chart shows a charge once the level
    /// has risen."
    pub charging_not_told: &'static str,
    /// Value of that row of a keyboard: "Stored in the keyboard".
    pub values_kept_by_keyboard: &'static str,
    /// Second sentence of the explanation of the polling rates of a keyboard:
    /// "After a change the keyboard disconnects for about a second."
    pub keyboard_rate_hint: &'static str,
    /// Warning below the polling rates while a high one is chosen: "A high
    /// rate gives the processor more work."
    pub high_rate_hint: &'static str,
    /// Switch that lets a wireless keyboard sleep when it is not used:
    /// "Sleep".
    pub sleep: &'static str,
    /// Name of the slider for the minutes after which the keyboard sleeps:
    /// "After no typing for (min)".
    pub sleep_after: &'static str,
    /// Explanation of the switch "Sleep": "The keyboard switches its lights
    /// off and sleeps when nothing is typed for this long. Any key wakes it.
    /// A new time counts from the next key press."
    pub sleep_help: &'static str,
    /// Warning while the keyboard never sleeps: "The battery empties faster
    /// when the keyboard never sleeps."
    pub sleep_never_hint: &'static str,
    /// Tab of a keyboard with its pairs of keys of which not both work: "Snap Tap" in
    /// every language, as players know it.
    pub snap_tap: &'static str,
    /// Title of the group on it, with the other name: "Snap Tap (SOCD)" in every language.
    pub snap_tap_title: &'static str,
    /// Button that starts to choose two keys for one more pair: "New pair".
    pub new_pair: &'static str,
    /// What a pair of keys is and how to make one.
    pub snap_tap_help: &'static str,
    /// In place of a pair while there are none, with an idea for the first one: "No pairs
    /// yet. The keys for left and right are a good first one."
    pub no_key_pairs: &'static str,
    /// Two keys that are a pair: "A and D".
    pub key_pair: fn(&str, &str) -> String,
    /// After the names of a pair, over the choices for it: "While you hold both, this
    /// works:"
    pub while_both_are_held: &'static str,
    /// Button that takes a pair of keys apart: "Separate".
    pub separate_keys: &'static str,
    /// The key of a pair that was pressed last works: "Latest".
    pub pair_latest: &'static str,
    /// This key of a pair always works: "Always A".
    pub pair_always: fn(&str) -> String,
    /// No key of a pair works: "Neither".
    pub pair_neither: &'static str,
    /// Below the picture of a pair while no key of it is held, with the names of both:
    /// "Hold A or D".
    pub pair_hold: fn(&str, &str) -> String,
    /// The same for a pair of which no key works while both are held: "Hold A or D. Both
    /// give nothing."
    pub pair_hold_neither: fn(&str, &str) -> String,
    /// The same while one key arrives in the game: "The game gets A".
    pub pair_gets: fn(&str) -> String,
    /// The same while both keys arrive: "The game gets A and D".
    pub pair_gets_both: fn(&str, &str) -> String,
    /// The same while keys are held and none arrives: "The game gets nothing".
    pub pair_gets_nothing: &'static str,
    /// Warning about games, below the choices for a pair.
    pub pair_warning: &'static str,
    /// What to do to make a pair of keys.
    pub pick_two_keys: &'static str,
    /// After the name of the first key of a new pair: "and … click the second key."
    pub pick_second_key: &'static str,
    /// Why this key, which does something else, cannot be in a pair.
    pub key_does_something_else: fn(&str) -> String,
    /// Why this key, such as Fn, can never be in a pair.
    pub key_cannot_be_paired: fn(&str) -> String,
    /// Why there can be no new pair, with how many the keyboard stores.
    pub no_room_for_pairs: fn(u8) -> String,
    /// In place of the pairs before they were read, on a connection without settings.
    pub pairs_not_read: &'static str,
    /// The same where they are being read, or could not be read.
    pub pairs_not_read_open_again: &'static str,
    /// The same while the keyboard does not answer.
    pub pairs_not_read_asleep: &'static str,
    /// Of a pair that is stored on one of its keys only, or not the same on both.
    pub pair_stored_in_part: &'static str,
    /// All pairs are switched on, as the keyboard told last; on the drawing of a headset its
    /// microphone or its volume limiter: "On".
    pub snap_tap_on: &'static str,
    /// The same when they are switched off, and beside the drawing of a mouse for the filter of
    /// its wheel, on the one of a headset for its volume limiter: "Off".
    pub snap_tap_off: &'static str,
    /// The same when it never told: "Not known yet".
    pub snap_tap_not_known: &'static str,
    /// Below "Off", with the shortcut: "Press Fn+S to switch it on."
    pub press_to_switch_on: fn(&str) -> String,
    /// Below "On", with the shortcut.
    pub press_to_switch_off: fn(&str) -> String,
    /// Below "Not known yet", with the shortcut. Nothing is wrong.
    pub press_to_know: fn(&str) -> String,
    /// Both keys of a pair arrive although one should not. [`Strings::press_shortcut`]
    /// follows if a key switches the pairs.
    pub both_keys_arrive: &'static str,
    /// "Press Fn+S."
    pub press_shortcut: fn(&str) -> String,
    /// In place of these when no key with Fn has the function any more.
    pub snap_tap_without_key: &'static str,
    /// The left one of two keys with this name: "Left Ctrl".
    pub left_key: fn(&str) -> String,
    /// The right one of two keys with this name: "Right Ctrl".
    pub right_key: fn(&str) -> String,
    /// An arrow key in words: "Up arrow".
    pub up_arrow_key: &'static str,
    /// "Down arrow".
    pub down_arrow_key: &'static str,
    /// "Left arrow".
    pub left_arrow_key: &'static str,
    /// "Right arrow".
    pub right_arrow_key: &'static str,
    /// The level that filters double presses, in the backup of a keyboard: "Debounce".
    pub debounce: &'static str,
    /// Title of the group with that level, among what single keys do: "Debounce (whole
    /// keyboard)".
    pub debounce_of_all_keys: &'static str,
    /// What the levels of the filter do.
    pub debounce_help: &'static str,
    /// Title of the group that tests the keys: "Key test".
    pub key_test: &'static str,
    /// What the test is for.
    pub key_test_hint: &'static str,
    /// Button that starts it.
    pub start_key_test: &'static str,
    /// Button that ends it.
    pub end_key_test: &'static str,
    /// What to do during the test, and how to end it with the keyboard.
    pub key_test_how: &'static str,
    /// The same on a keyboard with a volume roller, which is to be turned down first.
    pub key_test_how_with_roller: &'static str,
    /// In place of that while the window is not active.
    pub key_test_paused: &'static str,
    /// How many keys were pressed, of those that can be tested: "Tested: 61 of 98".
    pub tested_keys: fn(usize, usize) -> String,
    /// During the test, with the keys and how often: "Double presses: E (2×)".
    pub double_presses: fn(&str) -> String,
    /// The same while there is none.
    pub no_double_presses: &'static str,
    /// The result without one.
    pub no_key_typed_twice: &'static str,
    /// The keys that were not pressed or do not work: "No press seen: F7, Num 5".
    pub no_press_seen: fn(&str) -> String,
    /// After the names of some keys: "and 3 more".
    pub more_keys: fn(usize) -> String,
    /// The same of keys without an answer, while the drawing shows which were pressed.
    pub more_keys_without_dot: fn(usize) -> String,
    /// Heard on a key that was pressed during the test.
    pub key_tested: &'static str,
    /// Heard on a key that was pressed during the test and that only the keyboard itself tells of.
    pub key_tested_by_signal: &'static str,
    /// Heard on a key that typed twice.
    pub key_typed_twice: &'static str,
    /// Heard on a key that the test cannot see.
    pub key_cannot_be_tested: &'static str,
    /// Heard on a key that can be tested and was not pressed.
    pub key_not_seen: &'static str,
    /// These keys cannot be tested.
    pub keys_cannot_be_tested: fn(&str) -> String,
    /// These keys do something else, which the test cannot see: what to do.
    pub keys_not_at_default: fn(&str) -> String,
    /// These keys are told only while MyGearPanel controls the keyboard.
    pub keys_need_control: fn(&str) -> String,
    /// These keys are tested, but not for double presses.
    pub keys_by_signal: fn(&str) -> String,
    /// A way of the wheel: clockwise.
    pub turn_right: &'static str,
    /// The other way of the wheel.
    pub turn_left: &'static str,
    /// The wheel was pressed.
    pub turn_press: &'static str,
    /// A way of the volume roller.
    pub turn_quieter: &'static str,
    /// The other way of the volume roller.
    pub turn_louder: &'static str,
    /// During the test, what the wheel or the roller with this name did: "Wheel, seen: right."
    pub turn_seen: fn(&str, &str) -> String,
    /// After that, what it did not do yet: "Missing: left, press."
    pub turn_missing: fn(&str) -> String,
    /// Heard on it: "missing: left".
    pub turn_misses: fn(&str) -> String,
    /// How to turn it in the test.
    pub turn_how: &'static str,
    /// What to do once only the volume roller is left to test.
    pub roller_quiet_first: &'static str,
    /// The wheel or the roller with this name told both of these ways within one turn:
    /// "Wheel jumps: right and left".
    pub turn_jumps: fn(&str, &str, &str) -> String,
    /// Heard on it.
    pub turn_jumps_heard: &'static str,
    /// What it means that one jumps.
    pub key_test_wheel_help: &'static str,
    /// Said where nobody has seen yet what the volume roller and the media key send.
    pub key_test_untried_help: &'static str,
    /// What the test does not check of the volume roller.
    pub key_test_roller_help: &'static str,
    /// What the test may do on a keyboard with a key that plays music.
    pub key_test_play_help: &'static str,
    /// How to test, and what counts.
    pub key_test_help: &'static str,
    /// The same for a keyboard with a filter for double presses: what may help.
    pub key_test_debounce_help: &'static str,
    /// Title of the group about the backup of a device: "Backup of the settings".
    pub backup: &'static str,
    /// Explanation of that group: what the backup is and what is not in it.
    pub backup_help: &'static str,
    /// More of it for a keyboard: it has no macros.
    pub backup_help_macros: &'static str,
    /// In that group while there is no backup yet.
    pub backup_none: &'static str,
    /// In that group if the file is of no use.
    pub backup_unreadable: &'static str,
    /// The first line about a backup whose day is not known: "Saved".
    pub backup_saved: &'static str,
    /// A part of a backup: "Key colors".
    pub backup_key_colors: &'static str,
    /// Below the name of a part, before it was compared: "In the backup".
    pub backup_part_saved: &'static str,
    /// Below a part that the device holds like that: "The same".
    pub backup_part_same: &'static str,
    /// It differs, but it is not put back.
    pub backup_part_stays: &'static str,
    /// Below a part that the device holds in another way: "Different now".
    pub backup_part_differs: &'static str,
    /// Below a part that is written later: "Waiting".
    pub backup_part_waiting: &'static str,
    /// Below the part that is being written.
    pub backup_part_writing: &'static str,
    /// Below a part that is back: "Restored".
    pub backup_part_restored: &'static str,
    /// Below a part that is not back: "Not restored".
    pub backup_part_missing: &'static str,
    /// Button that compares the backup with the device: "Compare".
    pub backup_compare: &'static str,
    /// Button that puts back what differs: "Restore".
    pub backup_restore: &'static str,
    /// Beside the button "Compare".
    pub backup_compare_hint: &'static str,
    /// While the device is asked what it holds.
    pub backup_comparing: &'static str,
    /// Beside the button "Restore".
    pub backup_replaces: &'static str,
    /// When nothing differs.
    pub backup_is_same: &'static str,
    /// When something differs, but none of it can be put back.
    pub backup_nothing_to_restore: &'static str,
    /// While the parts are being written.
    pub backup_restoring: &'static str,
    /// When all parts are back.
    pub backup_restored: &'static str,
    /// All that can go back is back; the notes above tell what is not.
    pub backup_restored_but: &'static str,
    /// When the device did not say what it holds; the reason follows.
    pub backup_not_compared: &'static str,
    /// When a part could not be written; the reason follows.
    pub backup_not_restored: &'static str,
    /// The reason if a change of the macros must be finished first.
    pub backup_unfinished_macros: &'static str,
    /// Why nothing was compared or restored: our copy of the macros cannot be read.
    pub backup_macros_not_known: &'static str,
    /// Why something was not restored: the device took it, but has something else now.
    pub backup_not_kept: &'static str,
    /// Why a curve was not restored: the device has another one than when it was compared.
    pub backup_curve_changed: &'static str,
    /// A note after the comparison: the backup has the factory reset on a key.
    pub backup_leaves_out_reset: &'static str,
    /// A note after the comparison: the light has one color that nobody knows.
    pub backup_lacks_color: &'static str,
    /// A note after the comparison: the light has one color, which the device does not tell.
    pub backup_hides_color: &'static str,
    /// The same, but the backup does not have the color.
    pub backup_has_no_color: &'static str,
    /// The light gets another color than it had.
    pub backup_gets_last_color: &'static str,
    /// The effect in the backup is not known.
    pub backup_unknown_effect: &'static str,
    /// The curve of the user's own that the app keeps will be the one of the backup.
    pub backup_lost_curve: &'static str,
    /// The charging hub is not there, so its lights are left out.
    pub backup_hub_missing: &'static str,
    /// A value in the backup is not known.
    pub backup_unknown_value: &'static str,
    /// An earlier backup is damaged.
    pub backup_follows_damaged: &'static str,
    /// The first line about a backup, with its day: "Saved on 2 Dec 2026".
    pub backup_saved_on: fn(&str) -> String,
    /// A note after the comparison: how many keys play a macro and keep it.
    pub backup_kept_macros: fn(usize) -> String,
    /// A note after the comparison: how many keys get their default, because the backup only names their macro.
    pub backup_lost_macros: fn(usize) -> String,
    /// How many keys lose their pair, because its other key plays a macro.
    pub backup_lost_pairs: fn(usize) -> String,
    /// Before the lowest level of the filter: "Faster".
    pub debounce_faster: &'static str,
    /// After the highest level of the filter: "Safer".
    pub debounce_safer: &'static str,
    /// Tab of a headset with what the wearer hears: "Sound".
    pub sound: &'static str,
    /// Tab and group with the settings of the microphone: "Microphone".
    pub microphone: &'static str,
    /// Tab with the wheel and the button of a headset: "Controls".
    pub controls: &'static str,
    /// Tab with settings that are rarely changed: "Device".
    pub device: &'static str,
    /// Switch for active noise cancellation, also a function of the button:
    /// "Noise cancellation".
    pub noise_cancellation: &'static str,
    /// Slider from ambient sound to the strongest noise cancellation: "Level".
    pub noise_cancellation_level: &'static str,
    /// Explains the ends of the noise cancellation slider:
    /// "At 0% you hear your surroundings, at 100% the noise cancellation is strongest."
    pub noise_cancellation_hint: &'static str,
    /// Switch that amplifies quiet game sounds: "Game sound boost".
    pub hearing_boost: &'static str,
    /// Explains the game sound boost and gives the name the maker uses:
    /// "Makes quiet sounds louder. The headset calls it Superhuman Hearing."
    pub hearing_boost_hint: &'static str,
    /// Game sounds to amplify: "Footsteps".
    pub hearing_boost_footsteps: &'static str,
    /// Game sounds to amplify: "Gunshots".
    pub hearing_boost_gunshots: &'static str,
    /// Game sounds to amplify: the mode of older headsets: "Classic".
    pub hearing_boost_legacy: &'static str,
    /// Slider for how much the game sounds are amplified: "Strength".
    pub hearing_boost_level: &'static str,
    /// Beside the title of the microphone group, and beside the name of the headset, while
    /// the microphone is muted: "Muted".
    pub mic_muted: &'static str,
    /// Slider for the sensitivity of the microphone: "Sensitivity".
    pub mic_sensitivity: &'static str,
    /// Slider for how loud the wearer hears their own voice, also a function of the wheel:
    /// "Mic monitoring".
    pub mic_monitoring: &'static str,
    /// The same as a function of the wheel, where there is little room: "Monitoring".
    pub mic_monitoring_short: &'static str,
    /// Explains mic monitoring:
    /// "Mic monitoring is how loud you hear your own voice."
    pub mic_monitoring_hint: &'static str,
    /// Choice for discrete mic monitoring being off: "Off".
    pub mic_monitoring_off: &'static str,
    /// Choice for low discrete mic monitoring: "Low".
    pub mic_monitoring_low: &'static str,
    /// Choice for medium discrete mic monitoring: "Medium".
    pub mic_monitoring_medium: &'static str,
    /// Choice for high discrete mic monitoring: "High".
    pub mic_monitoring_high: &'static str,
    /// Switch for the noise gate, also a function of the wheel and the button:
    /// "Noise gate".
    pub noise_gate: &'static str,
    /// The same as a function of the wheel or the button, where there is little room: "Gate".
    pub noise_gate_short: &'static str,
    /// Slider for how loud a sound must be to pass the noise gate: "Threshold".
    pub noise_gate_level: &'static str,
    /// Explains the noise gate:
    /// "Cuts quiet sounds while you do not speak. A threshold that is too high also cuts quiet speech."
    pub noise_gate_hint: &'static str,
    /// Group with what the wheel changes: "Wheel".
    pub wheel: &'static str,
    /// Function of the wheel: balance between game and chat: "Game / chat".
    pub wheel_game_chat: &'static str,
    /// Function of the wheel: "Bass".
    pub wheel_bass: &'static str,
    /// Function of the wheel: "Treble".
    pub wheel_treble: &'static str,
    /// Explains the functions of the wheel that their short names do not:
    /// "“Monitoring” is how loud you hear your own voice. ..."
    pub wheel_help: &'static str,
    /// Group with what the button does: "Button".
    pub button: &'static str,
    /// Explains the functions of the button that their short names do not:
    /// "“Equalizer” chooses the next equalizer preset. ..."
    pub button_help: &'static str,
    /// Group with when the headset switches itself off: "Turn off when idle".
    pub auto_shut_off: &'static str,
    /// The headset does not switch itself off: "Never".
    pub auto_shut_off_never: &'static str,
    /// Switch for waking up when the headset is moved: "Turn on when moved".
    pub wake_on_motion: &'static str,
    /// Group with the brightness of the lights: "Charging hub lights".
    pub hub_lights: &'static str,
    /// Slider for the first light, also named in the hint of the step back: "Light 1".
    pub hub_light_first: &'static str,
    /// The same for the second light: "Light 2".
    pub hub_light_second: &'static str,
    /// Group with the battery that charges in the charging hub: "Spare battery".
    pub spare_battery: &'static str,
    /// Name of the bar with its charge: "In the charging hub".
    pub in_charging_hub: &'static str,
    /// In that group while the hub is empty: "No battery in the charging hub."
    pub no_spare_battery: &'static str,
    /// Switch that limits maximum output volume: "Volume limiter".
    pub volume_limiter: &'static str,
    /// Group with the brightness of the microphone mute light: "Mute light".
    pub mute_led: &'static str,
    /// Choice for the mute light being off, and on the drawing of a headset its noise
    /// cancellation: "Off".
    pub mute_led_off: &'static str,
    /// Choice for low mute light brightness: "Low".
    pub mute_led_low: &'static str,
    /// Choice for medium mute light brightness: "Medium".
    pub mute_led_medium: &'static str,
    /// Choice for high mute light brightness: "High".
    pub mute_led_high: &'static str,
    /// Group with Bluetooth settings of a headset: "Bluetooth".
    pub bluetooth: &'static str,
    /// Switch that enables Bluetooth automatically when the headset powers on:
    /// "Turn on Bluetooth with the headset".
    pub bluetooth_on_power_up: &'static str,
    /// Label above the choices for game audio during a Bluetooth call:
    /// "During Bluetooth calls".
    pub bluetooth_call_audio: &'static str,
    /// Choice during a Bluetooth call: "Keep game audio".
    pub bluetooth_call_do_nothing: &'static str,
    /// Choice during a Bluetooth call: "Lower by 12 dB".
    pub bluetooth_call_lower_12db: &'static str,
    /// Choice during a Bluetooth call: "Mute game audio".
    pub bluetooth_call_mute_game: &'static str,
    /// Group with an equalizer; its values are in decibels: "Equalizer (dB)".
    pub equalizer: &'static str,
    /// The same between the cups of the drawing of a headset, over the name of its preset. Also
    /// the function of the button that goes to the next preset: "Equalizer".
    pub equalizer_short: &'static str,
    /// Equalizer preset with the sound its maker tuned; a name, not translated.
    pub preset_signature: &'static str,
    /// Flat equalizer preset (all bands at 0 dB).
    pub preset_flat: &'static str,
    /// Equalizer preset for the game sound: "Bass".
    pub preset_bass: &'static str,
    /// Equalizer preset for the game sound: "Bass and treble".
    pub preset_bass_and_treble: &'static str,
    /// V-shaped equalizer preset for the game sound: "Smiley".
    pub preset_smiley: &'static str,
    /// Equalizer preset for the game sound: "Voices".
    pub preset_vocal: &'static str,
    /// Midrange-focused equalizer preset for the game sound: "Focus".
    pub preset_focus: &'static str,
    /// Equalizer preset for the microphone: "Full".
    pub preset_full: &'static str,
    /// Equalizer preset for the microphone: "Clear".
    pub preset_clear: &'static str,
    /// Equalizer preset for the microphone: "Smooth".
    pub preset_smooth: &'static str,
    /// Equalizer preset for the microphone: "Balanced".
    pub preset_balanced: &'static str,
    /// Shown as the preset when the user set the bands: "Custom".
    pub preset_custom: &'static str,
    /// Shown in place of the preset between the cups of the drawing of a headset, when the user
    /// moved a band of a preset and another curve is saved as "Custom": "Not saved".
    pub preset_not_saved: &'static str,
    /// Button below the bands then, which saves them as the curve of "Custom": "Save as
    /// Custom".
    pub save_as_custom: &'static str,
    /// Hint of that button: "Replaces the saved “Custom” curve".
    pub save_as_custom_hint: &'static str,
    /// Gain of an equalizer band, given in tenths of a decibel: "+3.5".
    pub gain: fn(i32) -> String,
    /// Short name of an equalizer band, given its frequency in hertz: "250",
    /// "1.6k".
    pub frequency: fn(u16) -> String,
    /// Name of a setting of a headset in a message about a failure:
    /// "auto shut-off".
    pub setting_auto_shut_off: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "wake on motion".
    pub setting_wake_on_motion: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "microphone sensitivity".
    pub setting_mic_sensitivity: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "mic monitoring".
    pub setting_mic_monitoring: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "noise gate".
    pub setting_noise_gate: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "game sound boost".
    pub setting_hearing_boost: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "noise cancellation".
    pub setting_noise_cancellation: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "wheel function".
    pub setting_wheel: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "button function".
    pub setting_button: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "equalizer".
    pub setting_equalizer: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "charging hub lights".
    pub setting_hub_lights: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "volume limiter".
    pub setting_volume_limiter: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "mute light".
    pub setting_mute_led: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "Bluetooth on power-up".
    pub setting_bluetooth_on_power_up: &'static str,
    /// Name of a setting of a headset in a message about a failure:
    /// "Bluetooth call audio".
    pub setting_bluetooth_call_attenuation: &'static str,
    /// Switch that sets the sensitivity of each axis on its own: "Separate
    /// X and Y".
    pub dpi_separate_xy: &'static str,
    /// Name of the row that says how far the cursor goes: "Hand moves 2.5 cm".
    pub hand_moves: &'static str,
    /// What that row says, e.g. "about 63% of screen".
    pub of_screen: fn(u32) -> String,
    /// Sentence about that row in the explanation of the sensitivity: "The bar is an
    /// estimate: pointer settings in Windows and games change the result."
    pub reach_help: &'static str,
    /// Name of the row with the lift-off distances (LOD is the usual
    /// abbreviation, kept in every language): "Lift-off (LOD)".
    pub lift_off: &'static str,
    /// Explanation of the lift-off distance: "How high the mouse can be lifted
    /// before it stops tracking."
    pub lift_off_hint: &'static str,
    /// Second sentence of the explanation of the lift-off distance: "In automatic
    /// surface mode the mouse uses this distance only on a surface that it recognises."
    pub lift_off_auto_hint: &'static str,
    /// The shortest lift-off distance: "Low".
    pub lift_off_low: &'static str,
    /// The middle lift-off distance: "Medium".
    pub lift_off_medium: &'static str,
    /// The longest lift-off distance: "High".
    pub lift_off_high: &'static str,
    /// Title of the group with the surface modes of a mouse:
    /// "Surface".
    pub surface: &'static str,
    /// Name of the row with the surface modes in that group: "Mode".
    pub surface_mode: &'static str,
    /// A surface mode of a mouse: it decides itself:
    /// "Automatic".
    pub surface_auto: &'static str,
    /// A surface mode of a mouse, for mouse pads made for games:
    /// "Gaming".
    pub surface_gaming: &'static str,
    /// A surface mode of a mouse, for every other surface:
    /// "Standard".
    pub surface_standard: &'static str,
    /// Explanation of the surface modes of a mouse:
    /// "How the mouse reads the mouse pad.".
    pub surface_help: &'static str,
    /// Last sentence of the explanation of a setting that the mouse keeps itself:
    /// "Stored in the mouse.".
    pub stored_in_mouse: &'static str,
    /// Title of the group with the switches of the main buttons (LIGHTFORCE is a product name):
    /// "Main buttons (LIGHTFORCE)".
    pub main_buttons: &'static str,
    /// The same buttons beside the drawing of the mouse, where there is little room:
    /// "Main buttons".
    pub main_buttons_short: &'static str,
    /// How the switches of the main buttons work: mechanical and optical:
    /// "Hybrid".
    pub switches_hybrid: &'static str,
    /// How the switches of the main buttons work: without the mechanical part:
    /// "Optical only".
    pub switches_optical: &'static str,
    /// The same beside the drawing of the mouse, where there is little room: "Optical".
    pub switches_optical_short: &'static str,
    /// Explanation of the switches of the main buttons:
    /// "With "Optical only", the mechanical part of the switch is not used."
    pub switches_help: &'static str,
    /// Name of the switch of the filter for a single step of the wheel
    /// (BHOP is the usual name, kept in every language):
    /// "Ignore a single scroll step (BHOP)".
    pub scroll_guard: &'static str,
    /// Name of the slider with the time within which the second step of the wheel has to follow:
    /// "Second step within (ms)".
    pub scroll_guard_time: &'static str,
    /// The wheel with that filter beside the drawing of the mouse, over the time or "Off":
    /// "Wheel (BHOP)".
    pub wheel_bhop: &'static str,
    /// Explanation of that filter:
    /// "The first step counts only if a second one follows within this time.".
    pub scroll_guard_help: &'static str,
    /// Second sentence of the explanation of the polling rates of a mouse:
    /// "The available rates depend on the connection."
    pub rates_depend: &'static str,
    /// Warning shown while Logitech G HUB runs (G HUB is a product name):
    /// "Logitech G HUB is running. MyGearPanel still works, but G HUB may
    /// overwrite these values."
    pub g_hub_running: &'static str,
    /// The same on the page of a mouse that works from its own memory, with a button that takes
    /// control: "Logitech G HUB is running. The mouse will go back to its own memory once you
    /// close it."
    pub g_hub_keeps_mouse: &'static str,
    /// Warning shown while SteelSeries GG runs (SteelSeries GG is a product
    /// name): "SteelSeries GG is running. MyGearPanel still works, but
    /// SteelSeries GG may overwrite lighting and the OLED display."
    pub steelseries_gg_running: &'static str,
    /// Warning while Turtle Beach Swarm II runs (keep the product name):
    /// "Turtle Beach Swarm II is running. Only one program can talk to the
    /// headset, so close it to use MyGearPanel."
    pub turtle_beach_swarm_running: &'static str,
    /// Warning while Corsair iCUE runs (keep the product name): "Corsair iCUE
    /// is running. Only one program can control the device. Quit iCUE
    /// completely, also from its icon near the clock: closing its window is
    /// not enough."
    pub icue_running: &'static str,
    /// Button that hides a message about a failure: "Dismiss".
    pub dismiss: &'static str,
    /// A setting, as named in failure messages: "sensitivity".
    pub setting_dpi: &'static str,
    /// A setting, as named in failure messages: "X/Y sensitivity".
    pub setting_dpi_xy: &'static str,
    /// A setting, as named in failure messages: "polling rate".
    pub setting_polling_rate: &'static str,
    /// A setting, as named in failure messages: "lift-off distance (LOD)".
    pub setting_lift_off: &'static str,
    /// A setting, as named in failure messages: "surface mode".
    pub setting_surface: &'static str,
    /// A setting, as named in failure messages: "LIGHTFORCE switch mode".
    pub setting_switches: &'static str,
    /// A setting, as named in failure messages: "scroll step filter (BHOP)".
    pub setting_scroll_guard: &'static str,
    /// A setting, as named in failure messages: "lighting".
    pub setting_lighting: &'static str,
    /// A setting, as named in failure messages: "brightness".
    pub setting_brightness: &'static str,
    /// A setting, as named in failure messages: "sleep time".
    pub setting_sleep: &'static str,
    /// A setting, as named in failure messages: "debounce level".
    pub setting_debounce: &'static str,
    /// A setting, as named in failure messages: "light effect".
    pub setting_stored_light: &'static str,
    /// The colors of single keys, as named in failure messages: "key colors".
    pub setting_key_colors: &'static str,
    /// A setting, as named in failure messages: "Snap Tap pair".
    pub setting_snap_tap: &'static str,
    /// Every setting at once, as named in failure messages: "settings".
    pub setting_all: &'static str,
    /// A device did not take a value the user chose, with the setting
    /// (one of the names above): "Could not change the polling rate."
    pub failure_apply: fn(&str) -> String,
    /// One of these messages after the name of its device: "PRO X SUPERLIGHT 2: Could
    /// not change the polling rate. ..."
    pub failure_of_device: fn(&str, &str) -> String,
    /// A device did not take a saved value when it connected, with the
    /// setting: "Could not restore the saved polling rate."
    pub failure_restore: fn(&str) -> String,
    /// A device did not give its current value, with the setting: "Could
    /// not read the polling rate."
    pub failure_read: fn(&str) -> String,
    /// A device that connected did not let MyGearPanel set its values: "MyGearPanel
    /// cannot control the device."
    pub failure_take_control: &'static str,
    /// A device did not go back to the settings in its own memory: "The device did not go
    /// back to its own memory."
    pub failure_release_control: &'static str,
    /// Saving pending changes to a device's own memory failed: "Could not save
    /// the settings on the device."
    pub failure_save: &'static str,
    /// A keyboard did not store what one of its keys shall do.
    pub failure_change_key: &'static str,
    /// Why a device failed, after one of the sentences above: "The device
    /// is asleep, off or out of range."
    pub reason_not_connected: &'static str,
    /// Why a device failed: "The device did not answer in time."
    pub reason_timed_out: &'static str,
    /// Why a device failed: "The device cannot take this value; nothing was
    /// sent."
    pub reason_invalid_value: &'static str,
    /// Why a device failed: "The device does not have this setting."
    pub reason_unsupported: &'static str,
    /// Why a device failed: "The device answered with an error."
    pub reason_protocol: &'static str,
    /// Why a device failed: "Windows could not talk to the device."
    pub reason_transport: &'static str,
    /// Why a device was not changed: "The settings of the device could not
    /// be saved first, so nothing was changed."
    pub reason_no_backup: &'static str,
    /// Why a pair was not stored: "The keys were changed meanwhile, so nothing was stored.
    /// Try again."
    pub reason_changed_meanwhile: &'static str,
    /// The settings file has no place (APPDATA is a Windows folder
    /// variable): "The settings cannot be saved: Windows names no folder
    /// for them (APPDATA). They last until MyGearPanel closes."
    pub save_no_location: &'static str,
    /// Writing the settings file failed: "Could not save the settings
    /// file. The values last until MyGearPanel closes."
    pub save_failed: &'static str,
    /// A file of saved settings was damaged: "Some saved settings were
    /// damaged and are not used. Copy: %APPDATA%\MyGearPanel"
    pub file_damaged: &'static str,
    /// A file of saved settings could not be read: "A settings file could
    /// not be read, so its settings are not used. The file stays in
    /// %APPDATA%\MyGearPanel, at least as a copy."
    pub file_unreadable: &'static str,
    /// The search for devices could not start: "Could not start looking
    /// for devices. Restart MyGearPanel."
    pub worker_failed: &'static str,

    // Update check.
    /// Button that starts the update check: "Check for updates".
    pub check_for_updates: &'static str,
    /// The same button, disabled while the check runs: "Checking for
    /// updates...".
    pub checking_for_updates: &'static str,
    /// The same button after a check, to run it again: "Check again".
    pub check_again: &'static str,
    /// Status next to the button while the check runs: "Asking GitHub
    /// Releases..." (GitHub Releases is a product name).
    pub asking_github: &'static str,
    /// Result of the check when nothing was ever released: "No releases have
    /// been published yet."
    pub update_no_releases: &'static str,
    /// Result of the check when the running version is the newest: "MyGearPanel
    /// is up to date."
    pub update_up_to_date: &'static str,
    /// Result of the check when a newer version exists, with that version:
    /// "MyGearPanel 0.2.0 is available."
    pub update_available: fn(&str) -> String,
    /// Result of the check when it failed, with the technical reason (in
    /// English): "Could not check for updates: no internet connection".
    pub update_failed: fn(&str) -> String,
    /// Message box when the app cannot start or must stop, with the reason, which
    /// may be in English: "MyGearPanel cannot run:" and the reason in a new line.
    pub cannot_run: fn(&str) -> String,
    /// Message box when the app is started while one that runs as administrator is
    /// there: "MyGearPanel already runs as administrator, so its window cannot be
    /// shown from here. Open it with its icon near the clock."
    pub runs_as_administrator: &'static str,
    /// Button after a check found a newer version; it downloads and installs
    /// that version and restarts the app: "Update and restart".
    pub update_and_restart: &'static str,
    /// The same button, disabled while the download runs: "Downloading...".
    pub downloading_update: &'static str,
    /// The same button after the download or the installation failed: "Try
    /// again".
    pub update_try_again: &'static str,
    /// Status while the download runs, with the version and the percent
    /// downloaded: "Downloading MyGearPanel 0.2.0: 45%".
    pub update_progress: fn(&str, u8) -> String,
    /// Status when the download or the installation failed, with the
    /// technical reason (in English): "Could not update: no internet
    /// connection".
    pub update_install_failed: fn(&str) -> String,
    /// Status after the restart when the new version runs: "MyGearPanel was
    /// updated to 0.2.0."
    pub update_installed: fn(&str) -> String,
    /// Status after the restart when the old version still runs, with the
    /// version that was wanted: "Could not install MyGearPanel 0.2.0. This
    /// version keeps working."
    pub update_not_installed: fn(&str) -> String,

    // Gallery page (sample values for developers, still translated so the
    // longest texts of every language can be checked there).
    /// Title of the gallery page: "Component gallery".
    pub gallery_title: &'static str,
    /// Caption next to the gallery title: "Every reusable element of
    /// mygearpanel-ui, with sample values" (mygearpanel-ui is a crate name).
    pub gallery_subtitle: &'static str,
    /// Tabs of a sample device page: "Overview", "Performance", "Lighting",
    /// "Buttons".
    pub gallery_tabs: [&'static str; 4],
    /// Title of the group with how a device is connected, and name of its row: "Connection".
    pub connection: &'static str,
    /// Title of the same group of a device that tells versions of its firmware: "Firmware and
    /// connection".
    pub firmware_and_connection: &'static str,
    /// Title of that group for a device that keeps its settings and tells no version:
    /// "Connection and settings".
    pub connection_and_settings: &'static str,
    /// Name of the row with the firmware version of the receiver: "Receiver".
    pub receiver: &'static str,
    /// Connection of a device through the wireless receiver, on the tab "Device", in the
    /// hint of the bar and, for a device without a battery level, beside its name:
    /// "Wireless receiver".
    pub connection_wireless: &'static str,
    /// Connection of a device over Bluetooth, in the bar at the left (at most 76 DIP at 12),
    /// on the tab "Device" and, for a device without a battery level, beside its name:
    /// "Bluetooth".
    pub connection_bluetooth: &'static str,
    /// Connection of a device with a cable, in the bar at the left (at most 76 DIP at 12),
    /// on the tab "Device" and, for a device without a battery level, beside its name:
    /// "Cable".
    pub connection_cable: &'static str,
    /// Mouse sensitivity, as a tile caption and a group title: "Sensitivity".
    pub sensitivity: &'static str,
    /// Name of a slider below buttons with common values: "Exact value".
    pub exact_value: &'static str,
    /// Last sentence of the explanation of the sensitivity: "MyGearPanel
    /// applies its values every time the mouse connects."
    pub values_kept_by_app: &'static str,
    /// Unit of mouse sensitivity: "DPI".
    pub unit_dpi: &'static str,
    /// Which DPI step is active, e.g. "Stage 3 of 4".
    pub dpi_stage: fn(usize, usize) -> String,
    /// Explanation of the sensitivity: "Lower values give finer aim, higher
    /// values faster turns."
    pub dpi_hint: &'static str,
    /// Second sentence of that explanation: "Up to five levels. The slider changes the chosen
    /// one." A level is one of the sensitivities that the user switches between.
    pub levels_help: &'static str,
    /// Hint of the square button that adds a sensitivity: "Add level".
    pub add_level: &'static str,
    /// The same while there is no room for one more: "Up to 5 levels. Remove one to add another."
    pub levels_full: &'static str,
    /// Hint of the square button that removes the chosen sensitivity, with its value:
    /// "Remove level 1600" or "Remove level X 800, Y 1600".
    pub remove_level: fn(&str) -> String,
    /// How often the mouse reports, as a tile caption and a group title:
    /// "Polling rate".
    pub polling_rate: &'static str,
    /// Unit of the polling rate: "Hz".
    pub unit_hz: &'static str,
    /// Time between two reports in milliseconds, e.g. "A report every 0.5
    /// ms" (use the decimal separator of the language).
    pub report_interval: fn(f64) -> String,
    /// Explanation of the polling rates of a wired device: "Higher rates react
    /// sooner but give the processor more work."
    pub polling_rate_hint: &'static str,
    /// Explanation of the polling rates of a device with a battery: "Higher
    /// rates react sooner but give the processor more work and shorten the
    /// battery life."
    pub polling_rate_battery_hint: &'static str,
    /// Battery, as a tile caption and a group title: "Battery".
    pub battery: &'static str,
    /// How long the battery lasts, in hours: "About 70 hours left".
    pub battery_time_left: fn(u32) -> String,
    /// A battery that is in use and not charging: "Discharging".
    pub discharging: &'static str,
    /// The kind of device "headset", before its firmware version and in the bar at the left
    /// when its model has no short name (at most 76 DIP wide): "Headset".
    pub headset: &'static str,
    /// Title of the group about charging: "Charging".
    pub charging: &'static str,
    /// A charging battery with the hours until full: "Charging, full in
    /// about 1 hour".
    pub charging_full_in: fn(u32) -> String,
    /// Name of the tab with the buttons and the wheel of a mouse, and title of the group
    /// with sample buttons: "Buttons".
    pub buttons: &'static str,
    /// Button that saves changed settings: "Apply".
    pub apply: &'static str,
    /// Button that undoes changed settings: "Reset".
    pub reset: &'static str,
    /// Sample of a button that cannot be clicked: "Disabled".
    pub disabled: &'static str,
    /// Link to every setting of a device: "Show all settings".
    pub show_all_settings: &'static str,
    /// Tab of a mouse with its sensitivity, polling rate and lift-off
    /// distance: "Sensor".
    pub sensor: &'static str,
    /// Switch on a device page that shows its battery on the taskbar: "Show
    /// battery on the taskbar".
    pub show_on_taskbar: &'static str,
    /// Title of the choice from which level down a battery is low: "Low battery
    /// level".
    pub low_battery_level: &'static str,
    /// What happens at that level: a notification, and a red battery on the
    /// taskbar.
    pub low_battery_level_hint: &'static str,
    /// The line in the chart of a battery where it gets low: "Low".
    pub battery_low: &'static str,
    /// Title of the group with how long a battery lasts: "Time left".
    pub time_left: &'static str,
    /// How long a battery lasts, in hours: "About 66 h of use"; 0 is less than
    /// one.
    pub hours_of_use: fn(u32) -> String,
    /// In place of the hours when the day is known: "Lasts until Thursday". It takes
    /// one of `until_weekdays` or a date.
    pub lasts_until: fn(&str) -> String,
    /// The same for the next day: "Lasts until tomorrow".
    pub lasts_until_tomorrow: &'static str,
    /// The same for a day far away: "Lasts more than a month".
    pub lasts_over_a_month: &'static str,
    /// The days of the week from Monday on, as they follow "until".
    pub until_weekdays: [&'static str; 7],
    /// In place of the hours while the battery charges: "Charging".
    pub battery_charges: &'static str,
    /// Below it, with the hours: "Full in about 2 hours".
    pub full_in: fn(u32) -> String,
    /// In place of the hours when the battery is full: "Fully charged".
    pub battery_full: &'static str,
    /// Below it: "It is on the cable".
    pub battery_full_hint: &'static str,
    /// In place of a value that is not known yet: "Not enough data yet".
    pub not_enough_data: &'static str,
    /// Below it: when it will be known.
    pub not_enough_data_hint: &'static str,
    /// In place of that hint once it began: how much of the use that is needed was
    /// measured, "Measured 3 of 5% of use".
    pub measured_of: fn(u32, u32) -> String,
    /// Below the hours that are left: "Full battery: about 45 h".
    pub full_battery: fn(u32) -> String,
    /// The chart shows the last "24 hours".
    pub last_day: &'static str,
    /// The chart shows the last "7 days".
    pub last_week: &'static str,
    /// The chart shows the last "30 days".
    pub last_month: &'static str,
    /// In the chart, in place of the level: "not measured".
    pub not_measured: &'static str,
    /// In the chart, a level that is expected: "about 35%".
    pub about_level: fn(f32) -> String,
    /// Name of the day of the last charge, or of a full battery put in: "Last charge or swap".
    pub last_charge: &'static str,
    /// The day of the last charge (today, a weekday or a date) and the level
    /// then: "Tuesday, to 100%".
    pub charged_to: fn(&str, u8) -> String,
    /// In its place while no charge was seen: "None seen yet".
    pub no_charge_yet: &'static str,
    /// "Today".
    pub today: &'static str,
    /// "Yesterday".
    pub yesterday: &'static str,
    /// The days of the week from Monday on: "Monday".
    pub weekday_names: [&'static str; 7],
    /// The months after the number of a day, short, from January on: "Jan".
    pub months: [&'static str; 12],
    /// Name of how fast a battery drains: "Drain in use".
    pub drain_rate: &'static str,
    /// How fast a battery drains, in tenths of a percent: "1.1% per hour".
    pub percent_per_hour: fn(u32) -> String,
    /// The right end of a chart over time: "Now".
    pub now: &'static str,
    /// The days of the week below a chart, short, from Monday on: "Mon".
    pub weekdays: [&'static str; 7],
    /// Title of the group about running in the background: "Background".
    pub background: &'static str,
    /// Switch that keeps the app running after its window is closed: "Keep
    /// running when the window is closed".
    pub close_to_tray: &'static str,
    /// Below that switch while it is on: where the app is then, and how to end it. It
    /// must be true with a battery on the taskbar and with an icon in the tray.
    pub close_to_tray_hint: &'static str,
    /// Switch that starts the app, hidden, when the user signs in to Windows:
    /// "Start with Windows".
    pub start_with_windows: &'static str,
    /// Warning below that switch when it is on, but the user has switched the app off
    /// among the startup apps of Windows.
    pub start_blocked: &'static str,
    /// Button below it that opens that page: "Open Windows settings".
    pub open_startup_apps: &'static str,
    /// Tray menu item that shows the window: "Open".
    pub tray_open: &'static str,
    /// Tray menu item that ends the app: "Exit".
    pub tray_exit: &'static str,
    /// Last line of the tray icon's tooltip when it has no room for every
    /// device, with how many are left out: "+2 more".
    pub tray_more: fn(usize) -> String,
    /// Title of the group with how long each charge lasted: "How long the battery
    /// lasted".
    pub charge_cycles: &'static str,
    /// Since when one of them lasts, with a day: "Since 24 Dec".
    pub since: fn(&str) -> String,
    /// How long it lasted in days, 0 for less than one: "5 days".
    pub days_long: fn(u32) -> String,
    /// The hours of use in it, and whether all were measured: "34 h of use", "at
    /// least 34 h of use".
    pub hours_in_use: fn(u32, bool) -> String,
    /// How many days it usually is: "A full battery usually lasts 7 days".
    pub usually_lasts: fn(u32) -> String,
    /// Title of the low-battery notification: "Low battery".
    pub low_battery_title: &'static str,
    /// Title above the choices when a device is reported as charged: "Notify when
    /// charged".
    pub charge_notice: &'static str,
    /// The first of these choices: "Off".
    pub charge_notice_off: &'static str,
    /// The others, with a level in percent: "At 80%".
    pub charge_notice_at: fn(u8) -> String,
    /// Title of the notification: "You can unplug it now".
    pub charged_title: &'static str,
    /// The name of such a device in the low-battery notification: "PRO X: charged".
    pub charged_line: fn(&str) -> String,
    /// Tab label for a device's display: "Display".
    pub display: &'static str,
    /// Title of the OLED group on a keyboard page: "OLED display".
    pub oled_display: &'static str,
    /// Switch that turns live stats on the keyboard's OLED display on or off:
    /// "Show clock, battery and load on the display".
    pub oled_live_stats: &'static str,
    /// Caption above the OLED refresh interval picker: "Refresh interval".
    pub oled_refresh_interval: &'static str,
    /// Caption above the OLED metric toggles: "Shown values (up to 4)".
    pub oled_metrics: &'static str,
    /// OLED metric label for the local clock: "Clock".
    pub oled_metric_clock: &'static str,
    /// OLED metric label for the battery of a connected MyGearPanel device:
    /// "Battery".
    pub oled_metric_battery: &'static str,
    /// OLED metric label for CPU utilization and temperature: "CPU".
    pub oled_metric_cpu_load: &'static str,
    /// OLED metric label for RAM utilization: "RAM".
    pub oled_metric_ram: &'static str,
    /// OLED metric label for NVIDIA GPU utilization and temperature: "GPU".
    pub oled_metric_gpu_temp: &'static str,
    /// Switch that shows the currently playing media track on the OLED display
    /// instead of stats while media plays: "Show currently playing track".
    pub oled_metric_now_playing: &'static str,
    /// Explanation of the keyboard display: what its icons show, and in the second line
    /// when it is black.
    pub oled_stay_light_hint: &'static str,
    /// The settings of a device come from MyGearPanel: "MyGearPanel".
    pub controlled_by_app: &'static str,
    /// Where the settings of a device come from, as a title and before the answer for a screen
    /// reader: "Settings source".
    pub settings_source: &'static str,
    /// The keyboard works from its own memory: "Keyboard memory".
    pub keyboard_memory: &'static str,
    /// The mouse works with the settings in its own memory: "Mouse memory".
    pub mouse_memory: &'static str,
    /// Explanation of the group "Settings source", for every device that has both:
    /// "MyGearPanel: what you set in the app works. Memory: what is stored in the device works.
    /// Switching deletes no profiles."
    pub settings_source_hint: &'static str,
    /// Added to it where MyGearPanel controls the keys too: what it hears, and what turns off
    /// when the user switches: "While MyGearPanel controls the keyboard, it is told about every key
    /// press. It does not send or store them, except in macros you record. Some games do not allow
    /// programs that press keys. A shortcut lock that is on turns off when you switch."
    pub source_keys_hint: &'static str,
    /// Bar above the lighting of a keyboard that works from its own memory: "The keyboard uses
    /// the lighting in its own memory. These colors cannot be read."
    pub memory_lights: &'static str,
    /// The same where the user chose one color for the whole keyboard: "The whole keyboard has
    /// the color chosen here."
    pub memory_one_color: &'static str,
    /// Bar above the keys of a keyboard that works from its own memory: "The keys do what is
    /// stored in the keyboard's memory."
    pub memory_keys: &'static str,
    /// Bar above the settings of a mouse that works from its own memory: "The mouse uses the
    /// settings in its own memory."
    pub memory_mouse: &'static str,
    /// Button of these bars: "Control from MyGearPanel".
    pub control_from_app: &'static str,
    /// Bar that says why MyGearPanel does not control a keyboard yet, with the program of its
    /// vendor: "SteelSeries GG is running. ...".
    pub held_back: fn(&str) -> String,
    /// Note above the options of a keyboard that MyGearPanel controls although the user never
    /// chose so. Its lights and its keys: "MyGearPanel now controls the lighting and keys.
    /// The keyboard's own profiles and macros are still in its memory."
    pub first_control: &'static str,
    /// The same for a keyboard of which only the lights can be controlled: "MyGearPanel now
    /// controls the lighting. The keyboard's own colors are still in its memory."
    pub first_control_lights: &'static str,
    /// Answer to that note that gives the keyboard back: "Use the keyboard's memory".
    pub use_keyboard_memory: &'static str,
    /// Answer to the note about the buttons of a mouse that gives the mouse back: "Use the
    /// mouse's memory".
    pub use_mouse_memory: &'static str,
    /// Answer to that note that leaves everything as it is: "OK".
    pub keep_control: &'static str,
    /// Name before the joined numbers of the profiles of a keyboard: "Profile".
    pub profile: &'static str,
    /// A profile by its name, in the menu of the profiles and on its button:
    /// "Profile 4".
    pub profile_named: fn(&str) -> String,
    /// Item of that menu that adds a profile: "Add profile".
    pub add_profile: &'static str,
    /// What `add_profile` will make: "Copy of profile 2".
    pub copy_of_profile: fn(&str) -> String,
    /// Why nothing can be added: "5 of 5", the profiles there are and the most.
    pub count_of: fn(usize, usize) -> String,
    /// Item of that menu that asks to delete the profile in force: "Delete profile 2".
    pub delete_profile: fn(&str) -> String,
    /// The answer to `ask_delete_profile` that deletes: "Delete".
    pub delete: &'static str,
    /// Question in the menu of the profiles: "Delete profile 2? Its colors, keys
    /// and macros are gone for good."
    pub ask_delete_profile: fn(&str) -> String,
    /// Below that question: what deleting leaves alone.
    pub keyboard_profiles_stay: &'static str,
    /// Tab with the G keys and the wheel of a keyboard: "Keys".
    pub keys: &'static str,
    /// Wheel function: the volume of Windows. "Volume".
    pub wheel_volume: &'static str,
    /// Wheel function: the next or previous track. "Tracks".
    pub wheel_tracks: &'static str,
    /// Wheel function: scrolling up and down. "Scroll".
    pub wheel_scroll: &'static str,
    /// Wheel function: scrolling to the sides. "Scroll sideways".
    pub wheel_scroll_sideways: &'static str,
    /// Wheel function: "Zoom".
    pub wheel_zoom: &'static str,
    /// Wheel function: "Nothing".
    pub wheel_nothing: &'static str,
    /// Title of the group about the extra keys of a keyboard: "G keys".
    pub g_keys: &'static str,
    /// Explanation of the drawing of the keys.
    pub keys_hint: &'static str,
    /// No key is picked on the drawing yet.
    pub pick_a_key: &'static str,
    /// The next click on the drawing says which key is pressed.
    pub choose_key_hint: &'static str,
    /// The key just clicked cannot be pressed by another one: "This key cannot
    /// be chosen. Click another one."
    pub key_cannot_be_chosen: &'static str,
    /// Why Fn has no other work.
    pub key_is_fixed: &'static str,
    /// The same for the roller of the volume.
    pub roller_is_fixed: &'static str,
    /// What a key does that was not changed: "as usual".
    pub key_as_usual: &'static str,
    /// Choice that gives a key its usual work back: "Default".
    pub key_default: &'static str,
    /// Choice that makes a key press another one or a shortcut.
    pub key_or_shortcut: &'static str,
    /// Choice of what a key does: something with the sound or the music.
    pub key_media: &'static str,
    /// Choice of what a key does: something with the keyboard itself. Also the kind
    /// of device before its firmware version.
    pub key_keyboard: &'static str,
    /// Choice that makes a key work as a button or the wheel of a mouse. Also
    /// the kind of device before its firmware version.
    pub key_mouse: &'static str,
    /// The left button of a mouse.
    pub mouse_left: &'static str,
    /// The right button of a mouse.
    pub mouse_right: &'static str,
    /// The middle button of a mouse.
    pub mouse_middle: &'static str,
    /// The button of a mouse that goes back.
    pub mouse_back: &'static str,
    /// The button of a mouse that goes forward.
    pub mouse_forward: &'static str,
    /// Turning the wheel of a mouse up.
    pub mouse_wheel_up: &'static str,
    /// Turning the wheel of a mouse down.
    pub mouse_wheel_down: &'static str,
    /// Tilting the wheel of a mouse to the left: "Wheel left".
    pub mouse_wheel_left: &'static str,
    /// Tilting the wheel of a mouse to the right: "Wheel right".
    pub mouse_wheel_right: &'static str,
    /// Two quick clicks of the button of a mouse that opens things: "Double click".
    pub mouse_double_click: &'static str,
    /// Function of a keyboard on a button, like all of these: brighter keys. Four stand in one row, so all of them are short.
    pub function_brighter: &'static str,
    /// Function of a keyboard: dimmer keys.
    pub function_dimmer: &'static str,
    /// Function of a keyboard: the next lighting effect.
    pub function_next_effect: &'static str,
    /// Function of a keyboard: the next color of the effect.
    pub function_next_color: &'static str,
    /// Function of a keyboard: a faster effect.
    pub function_faster: &'static str,
    /// Function of a keyboard: a slower effect.
    pub function_slower: &'static str,
    /// Both functions for the speed of the effect, in the list of shortcuts.
    pub function_speed: &'static str,
    /// Function of a keyboard: its lights off.
    pub function_light_off: &'static str,
    /// Function of a keyboard: the keys show the battery level.
    pub function_battery: &'static str,
    /// Function of a keyboard: a new connection on Bluetooth.
    pub function_connect_again: &'static str,
    /// Function of a keyboard: the Windows key does nothing.
    pub function_lock_windows: &'static str,
    /// Function of a keyboard: the same lock for a Mac.
    pub function_lock_command: &'static str,
    /// Function of a keyboard: [`Self::snap_tap`] on or off.
    pub function_snap_tap: &'static str,
    /// Function of a keyboard: it opens the page of its maker.
    pub function_maker_page: &'static str,
    /// Choice above the drawing: what the keys do by themselves.
    pub layer_plain: &'static str,
    /// Choice above the drawing: what the keys do while Fn is held.
    pub layer_with_fn: &'static str,
    /// Explanation of the drawing of keys that the keyboard stores itself.
    pub stored_keys_hint: &'static str,
    /// The next sentence of that, for a keyboard with pairs of keys.
    pub stored_keys_snap_tap_hint: &'static str,
    /// The last sentence of that, for a keyboard with [`Self::layer_with_fn`].
    pub stored_keys_fn_hint: &'static str,
    /// No key is picked on the drawing yet.
    pub pick_a_stored_key: &'static str,
    /// In place of what can be clicked while the keyboard is away or takes no settings:
    /// "Keys cannot be changed now."
    pub keys_cannot_change: &'static str,
    /// Title of the list of what the keys do with Fn.
    pub shortcuts_with_fn: &'static str,
    /// The button beside a picked key that goes back to the list of shortcuts.
    pub all_shortcuts: &'static str,
    /// Beside that title.
    pub pick_a_shortcut: &'static str,
    /// In place of that list when it is empty.
    pub no_shortcuts: &'static str,
    /// What a key does with Fn that has no shortcut there.
    pub no_shortcut: &'static str,
    /// Of a key or shortcut that the keyboard does not let anyone change.
    pub cannot_be_changed: &'static str,
    /// Why a key of a pair cannot get other work.
    pub key_is_in_pair: &'static str,
    /// Button that goes to the pair on the tab [`Self::snap_tap`].
    pub open_snap_tap: &'static str,
    /// Button that goes to the key on the tab [`Self::keys`].
    pub open_keys: &'static str,
    /// What a key does that MyGearPanel does not know.
    pub work_unknown: &'static str,
    /// Warning below the choices for such a key.
    pub unknown_work_is_lost: &'static str,
    /// What a key does that resets the keyboard.
    pub keyboard_reset: &'static str,
    /// Warning about that key.
    pub keyboard_reset_warning: &'static str,
    /// After [`Self::turn_reset_off`]: what the key does then, and that there is no way
    /// back.
    pub usual_after_reset: &'static str,
    /// Button that gives that key its usual work.
    pub turn_reset_off: &'static str,
    /// Of the last key with [`Self::function_lock_windows`].
    pub lock_may_stay_on: &'static str,
    /// Of the last key with [`Self::function_lock_command`].
    pub command_lock_may_stay_on: &'static str,
    /// Of the last key with [`Self::function_snap_tap`].
    pub pairs_may_stay_off: &'static str,
    /// In place of the keys before they were read, on a connection without settings.
    pub stored_keys_not_read: &'static str,
    /// The same where they are being read, or could not be read.
    pub stored_keys_not_read_open_again: &'static str,
    /// The same while the keyboard does not answer.
    pub stored_keys_not_read_asleep: &'static str,
    /// What a key works as: "Mouse: Back", with one of the names above.
    pub mouse_work: fn(&str) -> String,
    /// What a key of a pair does, with the name of the other one: "Pair with D".
    pub pair_with: fn(&str) -> String,
    /// The same as [`Self::usual_after_reset`] for a shortcut with Fn whose key has none
    /// from the factory, with the name of that key.
    pub reset_off_then: fn(&str) -> String,
    /// Name of the keys held together with the one chosen: "Together with".
    pub press_modifiers: &'static str,
    /// Name of the key that another one presses: "Key".
    pub press_key: &'static str,
    /// What turning the wheel does: "Turning".
    pub wheel_turning: &'static str,
    /// What pressing the wheel does: "Pressing".
    pub wheel_pressing: &'static str,
    /// Choice that makes a key press the keys recorded for it: "Macro".
    pub key_macro: &'static str,
    /// What stands for the keys of a macro without any: "nothing recorded yet".
    pub macro_is_empty: &'static str,
    /// Button that starts recording a macro: "Record".
    pub record: &'static str,
    /// Button that ends the recording: "Stop". [`Self::recording_hint`] names
    /// it.
    pub stop_recording: &'static str,
    /// Shown while a macro is recorded: how to end it. The keys do not work
    /// meanwhile.
    pub recording_hint: &'static str,
    /// Name of the keys recorded for a macro: "Recording".
    pub macro_recording: &'static str,
    /// Button that shows on the page what a macro does, without pressing any key:
    /// "Play".
    pub macro_play: &'static str,
    /// Stands for the keys of a macro that have no row of their own on its time line,
    /// their number given: "and 3 more". There is little room for it.
    pub macro_more_keys: fn(usize) -> String,
    /// A time given in milliseconds, in seconds: "0.57 s".
    pub seconds: fn(u32) -> String,
    /// Name of how a macro plays: "Playback".
    pub macro_playback: &'static str,
    /// How long a macro plays: "Once".
    pub macro_once: &'static str,
    /// How long a macro plays: while its key is held.
    pub macro_while_held: &'static str,
    /// How long a macro plays: until its key is pressed again.
    pub macro_until_pressed: &'static str,
    /// How a macro plays: its keys go down once and stay down until its key is pressed
    /// again. It must not be taken for [`Self::macro_while_held`] or
    /// [`Self::macro_until_pressed`], which play over and over.
    pub macro_hold: &'static str,
    /// How a macro plays: as often as the field beside it says, 2 to 255 times, or until
    /// its key is pressed again: "Several times".
    pub macro_times: &'static str,
    /// Behind the help button beside [`Self::macro_playback`]: what [`Self::macro_hold`]
    /// does, which it names.
    pub macro_hold_help: &'static str,
    /// In the same place: what [`Self::macro_times`] does, which it names.
    pub macro_times_help: &'static str,
    /// In the same place: some games have rules against macros.
    pub macro_games_help: &'static str,
    /// Name of the time between the keys of a macro: "Pauses".
    pub macro_pauses: &'static str,
    /// The pauses of a macro: "As recorded".
    pub macro_pauses_recorded: &'static str,
    /// The pauses of a macro: all the same, their length stands beside it: "Fixed".
    pub macro_pauses_fixed: &'static str,
    /// Below the time line of a macro while no bar is picked, with the recorded pauses:
    /// "Pick a bar to correct or remove it."
    pub macro_pick_hint: &'static str,
    /// The same with fixed pauses, which leave no times to correct:
    /// "Pick a bar to remove it."
    pub macro_remove_hint: &'static str,
    /// Name of the time a key of a macro is down, before a field with the milliseconds:
    /// "Held for".
    pub macro_held: &'static str,
    /// Name of the time after a key of a macro went up, before a field with the
    /// milliseconds: "Pause after".
    pub macro_pause_after: &'static str,
    /// Button that takes one press of a key out of a macro: "Remove".
    pub macro_remove: &'static str,
    /// Name of the bar with how much of the room for macros in a keyboard is used: "Space".
    pub macro_space: &'static str,
    /// Button that stores a macro in the keyboard: "Save in the keyboard".
    pub save_macro: &'static str,
    /// Beside [`Self::save_macro`], for a macro that only MyGearPanel has.
    pub macro_not_saved: &'static str,
    /// In the same place, without the button, for a macro that the key plays: "Saved in the
    /// keyboard".
    pub macro_is_saved: &'static str,
    /// While a macro or other work of a key that plays one is stored, which takes seconds.
    /// Nothing can be changed meanwhile.
    pub macros_saving: &'static str,
    /// While a change of the macros that broke off is finished.
    pub macros_finishing: &'static str,
    /// While all macros of a keyboard are removed.
    pub macros_removing: &'static str,
    /// Beside [`Self::save_macro`], for a macro that does not fit. Says what helps.
    pub macro_too_long: &'static str,
    /// In the same place when not even one key can be recorded.
    pub macros_are_full: &'static str,
    /// In the same place when the user took every key out of a macro that the keyboard still
    /// has. Names [`Self::key_default`].
    pub macro_without_keys: &'static str,
    /// Why a recording ended: there is no room for more keys.
    pub recording_was_full: &'static str,
    /// Why a recording ended: it took one minute.
    pub recording_was_long: &'static str,
    /// Why a recording ended: the user went to another window.
    pub recording_lost_window: &'static str,
    /// Why a recording ended: the page showed something else.
    pub recording_was_left: &'static str,
    /// A macro was not stored. The reason follows.
    pub macro_not_stored: &'static str,
    /// A change of all macros did not work. The reason follows.
    pub macros_not_changed: &'static str,
    /// Why a macro was not stored: a key in it.
    pub macro_unknown_key: &'static str,
    /// Why a macro was not stored: the file that must be written first.
    pub macro_no_copy: &'static str,
    /// After a macro was not stored: the key was already made free for it.
    pub key_does_nothing_now: &'static str,
    /// What a key does that plays a macro which the keyboard does not have: "Missing macro".
    pub macro_is_missing: &'static str,
    /// What such a key does. What helps follows.
    pub missing_macro_plays_all: &'static str,
    /// What helps then if MyGearPanel still knows the macro. Names [`Self::key_default`].
    pub save_macro_again: &'static str,
    /// What helps then if it does not.
    pub record_macro_again: &'static str,
    /// What a key does that plays a macro of another program.
    pub foreign_macro: &'static str,
    /// Title above [`Self::foreign_macros_text`].
    pub foreign_macros: &'static str,
    /// Why no macro can be stored: another program has stored some.
    pub foreign_macros_text: &'static str,
    /// Button that asks [`Self::ask_remove_macros`]: "Remove all macros".
    pub remove_all_macros: &'static str,
    /// The question before all macros are removed.
    pub ask_remove_macros: &'static str,
    /// Button that answers it: "Remove for good".
    pub remove_for_good: &'static str,
    /// Title above [`Self::macros_unreadable_text`].
    pub macros_unreadable: &'static str,
    /// Why no macro can be shown or stored: they were not read.
    pub macros_unreadable_text: &'static str,
    /// In place of the macro of a key before the macros were read.
    pub macros_not_read: &'static str,
    /// In place of what is known of the macros while the keyboard is not connected and they
    /// may have changed since they were read.
    pub macros_read_when_back: &'static str,
    /// Title above the texts about a change of the macros that broke off.
    pub macros_unfinished: &'static str,
    /// What a change that broke off means, and what helps. Names [`Self::finish_macros`].
    pub macros_unfinished_text: &'static str,
    /// Button that finishes it: "Finish the change".
    pub finish_macros: &'static str,
    /// The same when all macros were to be removed. Names [`Self::finish_removal`].
    pub removal_unfinished_text: &'static str,
    /// Button that finishes that: "Finish removing".
    pub finish_removal: &'static str,
    /// The same when somebody else has changed the keyboard since then, so only removing all
    /// macros helps.
    pub macros_unclear_text: &'static str,
    /// On the tab with the pairs of keys, after a change of the macros broke off.
    pub keys_wait_for_macros: &'static str,
    /// Behind the help button beside [`Self::macro_playback`], for a keyboard that stores its
    /// macros: who plays them.
    pub stored_macro_help: &'static str,
    /// In the same place: how long a macro lasts that is not in the keyboard.
    pub macro_draft_help: &'static str,
    /// In the same place: what stops a macro.
    pub macro_stops_help: &'static str,
    /// In the same place: what cannot and should not be recorded.
    pub macro_keys_help: &'static str,
    /// How many of the bytes for macros are used, of how many there are: "236 of 512 bytes".
    pub macro_bytes: fn(usize, usize) -> String,
    /// In the same place as [`Self::stored_macro_help`]: the milliseconds between two plays
    /// of a macro that plays over and over.
    pub macro_restart_help: fn(u32) -> String,
    /// Button that chooses the key of a shortcut on the drawing.
    pub choose_key: &'static str,
    /// Button that gives up what was started: "Cancel".
    pub cancel: &'static str,
    /// Key function, also the name of its key on the drawing: "Louder".
    pub volume_up: &'static str,
    /// Key function, also the name of its key on the drawing: "Quieter".
    pub volume_down: &'static str,
    /// Key function: "Play / pause".
    pub play_pause: &'static str,
    /// Key function: "Previous track".
    pub previous_track: &'static str,
    /// Key function: "Next track".
    pub next_track: &'static str,
    /// Key function: the next profile of the keyboard.
    pub next_profile: &'static str,
    /// The lock of Windows shortcuts, a group and a key function.
    pub shortcut_lock: &'static str,
    /// Name of the shortcuts that the lock is for: "What it locks".
    pub shortcut_lock_what: &'static str,
    /// Explanation of the lock of shortcuts.
    pub shortcut_lock_hint: &'static str,
    /// Shortcut that can be locked: "Windows key".
    pub windows_key: &'static str,
    /// Button that picks the letters of a keyboard: "Letters".
    pub group_letters: &'static str,
    /// Button that picks the arrow keys: "Arrows".
    pub group_arrows: &'static str,
    /// Button that picks the keys F1 to F12: "F keys".
    pub group_function_keys: &'static str,
    /// Button that picks the digits above the letters, not the number pad: "Digits".
    pub group_digits: &'static str,
    /// Button that picks the lights around a keyboard: "Edge".
    pub group_edge: &'static str,
    /// Explains how to color single keys on the drawing of a keyboard.
    pub key_colors_hint: &'static str,
    /// What a color is for while no key is picked: "Whole keyboard".
    pub whole_keyboard: &'static str,
    /// The button that says how many keys and lights are picked and drops them: "Selected:
    /// 4 ✕".
    pub parts_selected: fn(usize) -> String,
    /// What a color is for while no key is picked and the keys have not all the same one:
    /// "Several colors".
    pub several_colors: &'static str,
    /// Name of the buttons with the lighting effects: "Effect".
    pub effect: &'static str,
    /// Lighting effect: the chosen colors do not move.
    pub effect_static: &'static str,
    /// Lighting effect: the chosen colors get darker and brighter.
    pub effect_breathing: &'static str,
    /// Lighting effect: one color for all keys that keeps changing.
    pub effect_color_cycle: &'static str,
    /// Lighting effect: colors that move over the keyboard.
    pub effect_wave: &'static str,
    /// Lighting effect: a pressed key lights up and fades.
    pub effect_key_glow: &'static str,
    /// Lighting effect: a ring grows from each pressed key.
    pub effect_ripple: &'static str,
    /// Lighting effect: drops of color fall over the keyboard.
    pub effect_rain: &'static str,
    /// Lighting effect: a line goes over the keyboard, there and back.
    pub effect_sweep: &'static str,
    /// Lighting effect: colors that turn around the middle of the keyboard.
    pub effect_spiral: &'static str,
    /// Lighting effect: single keys softly light up and fade.
    pub effect_twinkle: &'static str,
    /// Lighting effect: flames rise from the bottom of the keyboard.
    pub effect_fire: &'static str,
    /// Lighting effect: wide bands of soft light drift over the keyboard.
    pub effect_aurora: &'static str,
    /// Lighting effect: a still passage from one color to another.
    pub effect_gradient: &'static str,
    /// Lighting effect: a key gets warmer the more often it is pressed.
    pub effect_heat_map: &'static str,
    /// Lighting effect: sparks fly from each pressed key.
    pub effect_sparks: &'static str,
    /// Lighting effect: bars follow the sound that the computer plays.
    pub effect_music: &'static str,
    /// Explanation of the lighting effect [`Self::effect_static`].
    pub effect_static_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_breathing`].
    pub effect_breathing_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_color_cycle`].
    pub effect_color_cycle_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_wave`].
    pub effect_wave_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_key_glow`].
    pub effect_key_glow_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_ripple`].
    pub effect_ripple_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_rain`].
    pub effect_rain_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_sweep`].
    pub effect_sweep_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_spiral`].
    pub effect_spiral_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_twinkle`].
    pub effect_twinkle_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_fire`].
    pub effect_fire_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_aurora`].
    pub effect_aurora_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_gradient`].
    pub effect_gradient_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_heat_map`].
    pub effect_heat_map_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_sparks`].
    pub effect_sparks_hint: &'static str,
    /// Explanation of the lighting effect [`Self::effect_music`].
    pub effect_music_hint: &'static str,
    /// Start of the explanation of every effect that follows the keys, and what the
    /// small keyboard on its tile means.
    pub follows_keys_hint: &'static str,
    /// End of that explanation: what happens to the pressed keys.
    pub typed_keys_hint: &'static str,
    /// Explanation of the signs on the tiles of the lighting effects.
    pub effects_hint: &'static str,
    /// Explanation of the signs on the tiles of the lighting effects for a
    /// keyboard that does not report pressed keys (only the note and "i").
    pub effects_lights_hint: &'static str,
    /// Filter of the lighting effects: every one. Keep the four words of the filter
    /// short, they share a line with the search.
    pub effects_all: &'static str,
    /// That filter: effects that run by themselves or stand still.
    pub effects_own: &'static str,
    /// That filter: effects that follow the keys.
    pub effects_keys: &'static str,
    /// That filter: effects that follow the sound.
    pub effects_sound: &'static str,
    /// In the empty field that finds a lighting effect by its name.
    pub effects_search: &'static str,
    /// Button below the first lighting effects that shows all of them; gets their number.
    pub effects_show_all: fn(usize) -> String,
    /// The same button while all are shown.
    pub effects_show_fewer: &'static str,
    /// In place of the lighting effects when the search finds none.
    pub effects_none: &'static str,
    /// Lighting effect: single keys dim and come back, or take a color for a while.
    pub effect_stars: &'static str,
    /// Lighting effect: flakes of light fall over the keyboard.
    pub effect_snow: &'static str,
    /// Lighting effect: slanted stripes move to one side.
    pub effect_tilt: &'static str,
    /// Lighting effect: rings grow from the middle to the edges, without a pressed key.
    pub effect_fountain: &'static str,
    /// Lighting effect: rows of color move down or up.
    pub effect_curtain: &'static str,
    /// Lighting effect: colors turn around the middle of the keyboard.
    pub effect_rotating: &'static str,
    /// Lighting effect: dark spots run from the middle to the sides like a pulse.
    pub effect_pulsating: &'static str,
    /// Lighting effect: one light runs along the rows, one after the other, like a snake.
    pub effect_flowing: &'static str,
    /// Lighting effect: two bars of light cross the keyboard and go back.
    pub effect_shuttle: &'static str,
    /// Lighting effect: every key has its own color, which changes.
    pub effect_colorful: &'static str,
    /// Lighting effect: a pressed key lights up and fades.
    pub effect_key_light: &'static str,
    /// Lighting effect: a pressed key goes dark and comes back.
    pub effect_key_dark: &'static str,
    /// Lighting effect: from a pressed key a light runs along its row.
    pub effect_along_row: &'static str,
    /// Lighting effect: from a pressed key two bars run to the sides.
    pub effect_two_bars: &'static str,
    /// Explanation of [`Self::effect_static`] as a keyboard shows it that runs its
    /// effects itself, like all of these with "stored".
    pub stored_static_hint: &'static str,
    /// See [`Self::effect_wave`].
    pub stored_wave_hint: &'static str,
    /// See [`Self::effect_breathing`].
    pub stored_breathing_hint: &'static str,
    /// See [`Self::effect_color_cycle`].
    pub stored_color_cycle_hint: &'static str,
    /// See [`Self::effect_stars`].
    pub stored_stars_hint: &'static str,
    /// See [`Self::effect_snow`].
    pub stored_snow_hint: &'static str,
    /// See [`Self::effect_tilt`].
    pub stored_tilt_hint: &'static str,
    /// See [`Self::effect_fountain`].
    pub stored_fountain_hint: &'static str,
    /// See [`Self::effect_curtain`].
    pub stored_curtain_hint: &'static str,
    /// See [`Self::effect_rotating`].
    pub stored_rotating_hint: &'static str,
    /// See [`Self::effect_pulsating`].
    pub stored_pulsating_hint: &'static str,
    /// See [`Self::effect_flowing`].
    pub stored_flowing_hint: &'static str,
    /// See [`Self::effect_shuttle`].
    pub stored_shuttle_hint: &'static str,
    /// See [`Self::effect_colorful`].
    pub stored_colorful_hint: &'static str,
    /// See [`Self::effect_key_light`].
    pub stored_key_light_hint: &'static str,
    /// See [`Self::effect_key_dark`].
    pub stored_key_dark_hint: &'static str,
    /// See [`Self::effect_ripple`].
    pub stored_rings_hint: &'static str,
    /// See [`Self::effect_along_row`].
    pub stored_along_row_hint: &'static str,
    /// See [`Self::effect_two_bars`].
    pub stored_two_bars_hint: &'static str,
    /// End of the explanation of every effect that a keyboard runs itself.
    pub stored_runs_hint: &'static str,
    /// After that sentence, for effects that follow the keys: what the drawing shows.
    pub stored_example_hint: &'static str,
    /// Explanation of the group with the effects that a keyboard runs itself.
    pub stored_effects_hint: &'static str,
    /// Note on the page of a keyboard whose light has one color, but nobody knows
    /// which. Only the colors can be used then.
    pub stored_color_unknown: &'static str,
    /// Note beside the effects of a keyboard that shows the colors of its single keys
    /// now. "Colors" is [`Self::effect_colors`].
    pub stored_key_colors: &'static str,
    /// Start of the note beside the colors of single keys while the keyboard shows
    /// the effect with this name in place of them.
    pub stored_shows_effect: fn(&str) -> String,
    /// Start of the same note while the light is off.
    pub stored_shows_nothing: &'static str,
    /// Start of the same note while the keyboard shows a light that the app does not
    /// know.
    pub stored_shows_unknown: &'static str,
    /// After one of the three sentences before: when the keyboard shows the colors on
    /// the drawing. [`Self::turn_on`] stands beside it.
    pub stored_colors_wait: &'static str,
    /// In place of that sentence while every key is dark, without the button.
    pub stored_no_colors: &'static str,
    /// After these sentences if the effect shown now has one color, but nobody knows
    /// which.
    pub stored_color_lost: &'static str,
    /// Button beside that note: the keyboard shows the colors of its keys.
    pub turn_on: &'static str,
    /// Note on the page of a keyboard that shows an effect which the app does not
    /// know.
    pub stored_light_unknown: &'static str,
    /// An effect in one color that the user picks, beside [`Self::wave_rainbow`].
    pub stored_one_color: &'static str,
    /// Button that takes the color of a key which the user then clicks: "From a key".
    pub take_color: &'static str,
    /// What the user does after [`Self::take_color`]: "Click a key". It has to stay short.
    pub take_color_hint: &'static str,
    /// Button that gives the keys with a color of their own the colors of the rest of the
    /// keyboard: "Clear own keys".
    pub clear_own_keys: &'static str,
    /// Says that a click on a color changes every key, because they have nothing in common:
    /// "Changes all keys".
    pub changes_all_keys: &'static str,
    /// Button that adds a color to a blend.
    pub blend_add: &'static str,
    /// Button that removes the chosen color of a blend.
    pub blend_remove: &'static str,
    /// A blend that goes from left to right.
    pub blend_across: &'static str,
    /// A blend that goes from top to bottom.
    pub blend_down: &'static str,
    /// A blend that goes from corner to corner.
    pub blend_diagonal: &'static str,
    /// A blend that goes from the middle to all sides.
    pub blend_from_middle: &'static str,
    /// Ready colors of a blend: orange, pink, violet.
    pub theme_sunset: &'static str,
    /// Ready colors of a blend: green, light and dark blue.
    pub theme_ocean: &'static str,
    /// Ready colors of a blend: greens.
    pub theme_forest: &'static str,
    /// Ready colors of a blend: yellow, orange, dark red.
    pub theme_lava: &'static str,
    /// Ready colors of a blend: pink, violet, light blue.
    pub theme_neon: &'static str,
    /// The last blend that the user made, beside the ready ones: "Own".
    pub theme_own: &'static str,
    /// Something turns against the hands of a clock.
    pub direction_counterclockwise: &'static str,
    /// Something turns like the hands of a clock.
    pub direction_clockwise: &'static str,
    /// Name of the speeds of a lighting effect: "Speed".
    pub effect_speed: &'static str,
    /// Speed of an effect: "Slow".
    pub speed_slow: &'static str,
    /// Speed of an effect between slow and fast.
    pub speed_normal: &'static str,
    /// Speed of an effect: "Fast".
    pub speed_fast: &'static str,
    /// Name of the directions of a wave or a gradient: "Direction".
    pub effect_direction: &'static str,
    /// A wave goes to the right.
    pub direction_right: &'static str,
    /// A wave goes to the left.
    pub direction_left: &'static str,
    /// A wave goes away from the user.
    pub direction_up: &'static str,
    /// A wave comes towards the user.
    pub direction_down: &'static str,
    /// Name of the choice between a rainbow and two colors.
    pub effect_colors: &'static str,
    /// A wave, a spiral, an aurora or the music with all colors, or a rainbow
    /// around the edge: "Rainbow".
    pub wave_rainbow: &'static str,
    /// A wave, a spiral, an aurora or the music in two colors that the user picks.
    pub wave_two_colors: &'static str,
    /// Label before the choice between the two colors of an effect: "Color to change".
    pub color_to_change: &'static str,
    /// The first color of an effect with two.
    pub effect_color: &'static str,
    /// The second color of an effect with two.
    pub effect_second_color: &'static str,
    /// Caption of the color that a heat map gives to seldom pressed keys.
    pub color_of_rare_keys: &'static str,
    /// Caption of the color that a heat map gives to often pressed keys.
    pub color_of_frequent_keys: &'static str,
    /// Caption of the color that the bars of the music have at their bottom.
    pub color_of_bar_bottom: &'static str,
    /// Caption of the color that the bars of the music have at their top.
    pub color_of_bar_top: &'static str,
    /// Name of the choice what the lights that are no keys show: "Edge, logo and
    /// wheel".
    pub edge_lights: &'static str,
    /// The edge, the logo and the wheel keep the colors the user gave them.
    pub edge_own_colors: &'static str,
    /// The edge, the logo and the wheel take part in the effect.
    pub edge_like_keys: &'static str,
    /// Name of the keys that show a state, e.g. that Caps Lock is on:
    /// "Indicators".
    pub indicators: &'static str,
    /// Explanation of the indicators.
    pub indicators_hint: &'static str,
    /// The profile button on the drawing of a keyboard: "Profile".
    pub part_profile: &'static str,
    /// The light around the wheel on the drawing: "Ring".
    pub part_wheel_ring: &'static str,
    /// The shortcut lock button on the drawing: "Lock".
    pub part_lock: &'static str,
    /// The logo on the drawing: "Logo".
    pub part_logo: &'static str,
    /// The key that opens the calculator, on the drawing: "Calculator".
    pub part_calculator: &'static str,
    /// Key function, also the name of its key on the drawing: "Mute sound". Not "Mute"
    /// alone, which beside a headset reads as its microphone.
    pub part_mute: &'static str,
    /// The stop button on the drawing: "Stop".
    pub part_stop: &'static str,
    /// The button for the previous track on the drawing: "Prev".
    pub part_previous: &'static str,
    /// The play button on the drawing: "Play".
    pub part_play: &'static str,
    /// The button for the next track on the drawing: "Next".
    pub part_next: &'static str,
    /// The roller for the volume: "Volume roller".
    pub part_volume_roller: &'static str,
    /// Hint of the button that says how many keys are selected ("Selected: 4 ✕") and drops
    /// them: "Deselect".
    pub deselect: &'static str,
    /// What a screen reader is told for the button with the number of selected parts.
    pub deselect_count: fn(usize) -> String,
    /// Button that takes back the last color: "Undo".
    pub undo: &'static str,
    /// Hint of the button that gives a setting its old value back, with the name of the setting
    /// within a sentence and that value: "Back to: sensitivity, 1600 DPI".
    pub back_to: fn(&str, &str) -> String,
    /// The old value of a switch in that hint: "on".
    pub switch_on: &'static str,
    /// The same of a switch that was off: "off".
    pub switch_off: &'static str,
    /// Title of the lighting group on a keyboard page: "Lighting".
    pub lighting: &'static str,
    /// Lighting mode that keeps the lighting stored in the keyboard:
    /// "From memory".
    pub lighting_onboard: &'static str,
    /// Lighting mode that sets one solid RGB color across the keyboard:
    /// "Static color".
    pub lighting_static: &'static str,
    /// Name of the preset color swatches: "Preset colors". The picker shows them without it.
    pub lighting_presets: &'static str,
    /// Name of the row of colors that the user chose last.
    pub lighting_last_colors: &'static str,
    /// Caption above the brightness slider: "Brightness".
    pub lighting_brightness: &'static str,
    /// Name of the color black among the preset colors: "Off".
    pub color_off: &'static str,
    /// Explanation of the keyboard lighting: "“From memory” keeps the lighting
    /// that is stored in the keyboard. Brightness scales the static color."
    pub lighting_hint: &'static str,
    /// Told in place of the "i" of an explanation, with the title that it explains:
    /// "Help: Lighting".
    pub help_for: fn(&str) -> String,
    /// Told in place of the "…" of the profiles: "Profile options".
    pub profile_options: &'static str,
    /// Told in place of the drawing of a device, with its name: "Drawing: K100".
    pub drawing_of: fn(&str) -> String,
    /// Told as the level of a row of bars: "Level 4 of 5".
    pub level_of: fn(usize, usize) -> String,
    /// Told in place of the field of a color and of its code: "Color".
    pub color: &'static str,
    /// Told in place of the strip beside that field: "Color brightness".
    pub color_brightness: &'static str,
    /// Told for the ready colors, in their order: "red", "orange" and so on.
    pub color_names: [&'static str; 8],
    /// Told in place of the cross that empties a field: "Clear text".
    pub clear_text: &'static str,
    /// Told once, after its name, when a device that was silent answers again: "Connected".
    pub connected: &'static str,
    /// Told once when the recording of a macro ends: "Recording ended".
    pub recording_ended: &'static str,
    /// The months in words, as they stand after a day of the month: "January".
    pub spoken_months: [&'static str; 12],
    /// Told for the bar with the colors of a gradient: "Gradient colors".
    pub gradient_colors: &'static str,
    /// Told for one color of it, with its number, their count and its name:
    /// "Color 2 of 3, red".
    pub gradient_handle: fn(usize, usize, &str) -> String,
    /// Told for a light on the edge of a keyboard, which has no name: "Edge light 3".
    pub edge_light: fn(usize) -> String,
    /// What the chart of a battery shows: the level now, if the chart reaches now, the
    /// lowest one, and its first and last day.
    pub chart_told: fn(Option<u8>, u8, &str, &str) -> String,
    /// Told for the time line of a macro: "Timeline of the macro".
    pub macro_line: &'static str,
    /// The names of the punctuation keys `` ` - = [ ] \ ; ' , . / * + `` in this order, for a
    /// screen reader.
    pub punctuation_names: [&'static str; 13],
    /// Returns a shown text with its abbreviations as words, for a screen reader.
    pub in_words: fn(&str) -> String,
    /// What a screen reader is told of the levels that a charge cycle went between.
    pub levels_told: fn(u8, u8) -> String,
    /// What a screen reader is told between the first and the last day of a span: "to".
    pub period_to: &'static str,
    /// What that shows: the keys pressed, how many more follow, and how long it takes in
    /// milliseconds.
    pub macro_told: fn(&[&str], usize, u32) -> String,
    /// Told before that while a press is picked, with its number, their count and its key:
    /// "press 2 of 9, Win".
    pub macro_picked: fn(usize, usize, &str) -> String,
}
