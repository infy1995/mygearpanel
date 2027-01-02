//! English texts, the source of every translation.

use crate::{Language, PluralCategory, Strings};

/// Every text in English.
pub(crate) const EN: Strings = Strings {
    desk: "Desk",
    open_device: |name| format!("Open {name}"),
    mouse: "Mouse",
    keyboard: "Keyboard",
    bar_error: "Error",
    bar_in_use: "In use",
    bar_restarting: "Restarting",
    bar_offline: "Offline",
    bar_wireless: "Wireless",
    microphone_is_muted: "Microphone muted",
    connect_device: "Connect a device",
    no_devices_hint: "A supported mouse, keyboard or headset shows up here by itself.",
    supported_devices: "Supported devices",
    about: "About",
    about_description: "One lightweight app for the settings of your mouse, keyboard and \
                        headset, whatever the brand. Open source under GPL-3.0-or-later.",
    open_log_folder: "Open log folder",
    language: "Language",
    settings: "Settings",
    updates: "Updates",

    searching_devices: "Searching for devices...",
    not_connected: "Not connected",
    restarting: "Restarting…",
    in_use: "In use by another program",
    not_connected_hint: "The device is asleep, off or out of range. These values are applied \
                         when it connects again.",
    buttons_left_out: "Buttons use their factory functions. Your own are still stored in \
                       the mouse.",
    battery_level,
    battery_not_connected,
    battery_last,
    low_battery_badge,
    low_battery_told,
    not_answering: "Not answering",
    press_any_key: "press any key",
    move_mouse: "move the mouse",
    switch_on_headset: "turn on the headset",
    turn_on_headset: "Turn on the headset to change its settings.",
    headset_silent: "The headset does not answer: it is off, out of range or connected to the \
                     transmitter of another computer. In that case switch it off, and on again \
                     while that computer is off or its transmitter is unplugged.",
    values_kept_by_headset: "Stored in the headset",
    connect_keyboard: "The keyboard is not connected.",
    keyboard_asleep: "The keyboard does not answer: it is asleep, off, out of range, unplugged \
                      or on another connection. Press any key or check its switch.",
    keyboard_on_bluetooth: "Connect the cable or the receiver to change settings. What the \
                            keyboard has stored keeps working.",
    charging_not_told: "On Bluetooth the keyboard does not tell whether it charges. The chart \
                        shows a charge once the level has risen.",
    values_kept_by_keyboard: "Stored in the keyboard",
    keyboard_rate_hint: "After a change the keyboard disconnects for about a second.",
    high_rate_hint: "A high rate gives the processor more work.",
    sleep: "Sleep",
    sleep_after: "After no typing for (min)",
    sleep_help: "The keyboard switches its lights off and sleeps when nothing is typed for this \
                 long. Any key wakes it. A new time counts from the next key press.",
    sleep_never_hint: "The battery empties faster when the keyboard never sleeps.",
    snap_tap: "Snap Tap",
    snap_tap_title: "Snap Tap (SOCD)",
    new_pair: "New pair",
    snap_tap_help: "While you hold both keys of a pair, the keyboard sends only one of them, \
                     or neither. In games this lets you change direction faster. Others \
                     call it SOCD. For a pair of your own click \"New pair\" and then two \
                     keys. Fn+S switches Snap Tap on and off, unless you changed that on the \
                     tab \"Keys\". The keyboard tells only then whether it is on, so the state \
                     here is wrong if you switched it while MyGearPanel was closed.",
    no_key_pairs: "No pairs yet. The keys for left and right are a good first one.",
    key_pair,
    while_both_are_held: "While you hold both, this works:",
    separate_keys: "Separate",
    pair_latest: "Latest",
    pair_always,
    pair_neither: "Neither",
    pair_hold,
    pair_hold_neither,
    pair_gets,
    pair_gets_both,
    pair_gets_nothing: "The game gets nothing",
    pair_warning: "Some games and tournaments forbid such pairs.",
    pick_two_keys: "Click two keys that should not work together.",
    pick_second_key: "and … click the second key.",
    key_does_something_else,
    key_cannot_be_paired,
    no_room_for_pairs,
    pairs_not_read: "The pairs were not read yet.",
    pairs_not_read_open_again: "The pairs were not read yet. If they do not appear, open this tab \
                                again.",
    pairs_not_read_asleep: "The pairs were not read yet. Press a key to wake the keyboard.",
    pair_stored_in_part: "This pair was stored only in part. Separate the keys, then pair them \
                          again.",
    snap_tap_on: "On",
    snap_tap_off: "Off",
    snap_tap_not_known: "State unknown",
    press_to_switch_on,
    press_to_switch_off,
    press_to_know,
    both_keys_arrive: "Both keys arrive: Snap Tap seems to be off.",
    press_shortcut,
    snap_tap_without_key: "No key with Fn switches it. You can give one this function on the tab \"Keys\".",
    left_key,
    right_key,
    up_arrow_key: "Up arrow",
    down_arrow_key: "Down arrow",
    left_arrow_key: "Left arrow",
    right_arrow_key: "Right arrow",
    debounce: "Debounce",
    debounce_of_all_keys: "Debounce (whole keyboard)",
    debounce_help: "A worn switch can report one press twice. A higher level is meant to filter \
                    that, but keys may react a little later. The levels are those of the maker; \
                    no difference could be measured on short taps.",
    key_test: "Key test",
    key_test_hint: "Find a key that does not work or types twice.",
    start_key_test: "Start the test",
    end_key_test: "End",
    key_test_how: "Press each key a few times. Hold Esc for 2 seconds and let go to end.",
    key_test_how_with_roller: "Press each key a few times. Turn the roller down first. Hold Esc for 2 seconds and let go to end.",
    key_test_paused: "Paused: click this window to go on.",
    tested_keys,
    double_presses,
    no_double_presses: "Double presses: none",
    no_key_typed_twice: "No key typed twice in this test.",
    no_press_seen,
    more_keys,
    more_keys_without_dot,
    key_tested: "tested",
    key_tested_by_signal: "tested, signal only",
    key_typed_twice: "double press",
    key_cannot_be_tested: "cannot be tested",
    key_not_seen: "no press seen",
    keys_cannot_be_tested,
    keys_not_at_default,
    keys_need_control,
    keys_by_signal,
    turn_right: "right",
    turn_left: "left",
    turn_press: "press",
    turn_quieter: "quieter",
    turn_louder: "louder",
    turn_seen,
    turn_missing,
    turn_misses,
    turn_how: "Turn slowly and stop between the ways.",
    roller_quiet_first: "The roller changes the volume: turn it down first, then up.",
    turn_jumps,
    turn_jumps_heard: "jumps",
    key_test_wheel_help: "“Jumps”: you turn one way, but it signals both.",
    key_test_untried_help: "Nobody has tried the roller and the media key on a real keyboard yet. No reaction does not have to mean a fault.",
    key_test_roller_help: "Pressing the roller is not checked.",
    key_test_play_help: "The play key may start music.",
    key_test_help: "Press calmly, one key at a time. Test a single double press again: fast \
                    tapping can cause it. Keys of another keyboard count too.\nWhile the Windows key \
                    is locked, the test does not see it. The volume changes during the test. \
                    Nothing is saved.",
    key_test_debounce_help: "If a key types twice, a higher debounce level can help.",
    backup: "Backup of the settings",
    backup_help: "MyGearPanel saves the settings of the device before it changes them for the first time, and never overwrites that file. Here you can put them back.",
    backup_help_macros: "Macros are not part of it.",
    backup_none: "There is none yet. MyGearPanel makes it by itself before its first change.",
    backup_unreadable: "The file is damaged or cannot be read, so nothing can be restored. MyGearPanel leaves it as it is.",
    backup_saved: "Saved",
    backup_key_colors: "Key colors",
    backup_part_saved: "In the backup",
    backup_part_same: "The same",
    backup_part_stays: "Stays as it is",
    backup_part_differs: "Different now",
    backup_part_waiting: "Waiting",
    backup_part_writing: "Restoring…",
    backup_part_restored: "Restored",
    backup_part_missing: "Not restored",
    backup_compare: "Compare",
    backup_restore: "Restore",
    backup_compare_hint: "First compare: you see what differs, and nothing is changed.",
    backup_comparing: "Comparing…",
    backup_replaces: "This replaces what is set in the marked parts now.",
    backup_is_same: "Everything is as in the backup.",
    backup_nothing_to_restore: "There is nothing to restore.",
    backup_restoring: "Restoring… Leave the device connected.",
    backup_restored: "The settings from the backup are back.",
    backup_restored_but: "Restored, except for what is said above.",
    backup_not_compared: "The backup could not be compared.",
    backup_not_restored: "Not everything was restored.",
    backup_unfinished_macros: "A change of the macros broke off. Finish it on the tab \"Keys\" first.",
    backup_macros_not_known: "MyGearPanel cannot read its own file with the macros.",
    backup_curve_changed: "The equalizer was changed meanwhile, so it stays as it is.",
    backup_not_kept: "The device took the settings, but has other ones now.",
    backup_leaves_out_reset: "The shortcut for the factory reset is not put back on its key.",
    backup_lacks_color: "The light is left out: its color is not known. Choose any color on the tab \"Lighting\", then compare again.",
    backup_hides_color: "The keyboard does not tell the color of its light, so the color was not compared.",
    backup_has_no_color: "The backup does not have the color of the light, so the color was not compared.",
    backup_gets_last_color: "The backup does not have the color of the light. It gets the one that you chose last.",
    backup_unknown_effect: "The light is left out: MyGearPanel does not know its effect in the backup.",
    backup_lost_curve: "The equalizer curve of the backup takes the place of your own one.",
    backup_hub_missing: "The headset is not connected through its charging hub, so the lights of \
                         the hub stay as they are.",
    backup_unknown_value: "The backup has a value that MyGearPanel does not know, so that part stays as it is.",
    backup_follows_damaged: "The first backup is damaged. This one was made later, after other changes.",
    backup_saved_on,
    backup_kept_macros,
    backup_lost_macros,
    backup_lost_pairs,
    debounce_faster: "Faster",
    debounce_safer: "Safer",
    sound: "Sound",
    microphone: "Microphone",
    controls: "Controls",
    device: "Device",
    noise_cancellation: "Noise cancellation",
    noise_cancellation_level: "Level",
    noise_cancellation_hint: "At 0% you hear your surroundings, at 100% the noise cancellation is strongest.",
    hearing_boost: "Game sound boost",
    hearing_boost_hint: "Makes quiet sounds louder. The headset calls it Superhuman Hearing.",
    hearing_boost_footsteps: "Footsteps",
    hearing_boost_gunshots: "Gunshots",
    hearing_boost_legacy: "Classic",
    hearing_boost_level: "Strength",
    mic_muted: "Muted",
    mic_sensitivity: "Sensitivity",
    mic_monitoring: "Mic monitoring",
    mic_monitoring_short: "Monitoring",
    mic_monitoring_hint: "Mic monitoring is how loud you hear your own voice.",
    mic_monitoring_off: "Off",
    mic_monitoring_low: "Low",
    mic_monitoring_medium: "Medium",
    mic_monitoring_high: "High",
    noise_gate: "Noise gate",
    noise_gate_short: "Gate",
    noise_gate_level: "Threshold",
    noise_gate_hint: "Cuts quiet sounds while you do not speak. A threshold that is too high also cuts quiet speech.",
    wheel: "Wheel",
    wheel_game_chat: "Game / chat",
    wheel_bass: "Bass",
    wheel_treble: "Treble",
    wheel_help: "“Monitoring” is how loud you hear your own voice. “Gate” is the noise gate, which cuts quiet sounds while you do not speak.",
    button: "Button",
    button_help: "“Equalizer” chooses the next equalizer preset. “Gate” switches the noise gate, which cuts quiet sounds while you do not speak, on or off.",
    auto_shut_off: "Turn off when idle",
    auto_shut_off_never: "Never",
    wake_on_motion: "Turn on when moved",
    hub_lights: "Charging hub lights",
    hub_light_first: "Light 1",
    hub_light_second: "Light 2",
    spare_battery: "Spare battery",
    in_charging_hub: "In the charging hub",
    no_spare_battery: "No battery in the charging hub.",
    volume_limiter: "Volume limiter",
    mute_led: "Mute light",
    mute_led_off: "Off",
    mute_led_low: "Low",
    mute_led_medium: "Medium",
    mute_led_high: "High",
    bluetooth: "Bluetooth",
    bluetooth_on_power_up: "Turn on Bluetooth with the headset",
    bluetooth_call_audio: "During Bluetooth calls",
    bluetooth_call_do_nothing: "Keep game audio",
    bluetooth_call_lower_12db: "Lower by 12 dB",
    bluetooth_call_mute_game: "Mute game audio",
    equalizer: "Equalizer (dB)",
    equalizer_short: "Equalizer",
    preset_signature: "Signature",
    preset_flat: "Flat",
    preset_bass: "Bass",
    preset_bass_and_treble: "Bass and treble",
    preset_smiley: "Smiley",
    preset_vocal: "Voices",
    preset_focus: "Focus",
    preset_full: "Full",
    preset_clear: "Clear",
    preset_smooth: "Smooth",
    preset_balanced: "Balanced",
    preset_custom: "Custom",
    preset_not_saved: "Not saved",
    save_as_custom: "Save as Custom",
    save_as_custom_hint: "Replaces the saved “Custom” curve",
    gain,
    frequency,
    setting_auto_shut_off: "auto shut-off",
    setting_wake_on_motion: "wake on motion",
    setting_mic_sensitivity: "microphone sensitivity",
    setting_mic_monitoring: "mic monitoring",
    setting_noise_gate: "noise gate",
    setting_hearing_boost: "game sound boost",
    setting_noise_cancellation: "noise cancellation",
    setting_wheel: "wheel function",
    setting_button: "button function",
    setting_equalizer: "equalizer",
    setting_hub_lights: "charging hub lights",
    setting_volume_limiter: "volume limiter",
    setting_mute_led: "mute light",
    setting_bluetooth_on_power_up: "Bluetooth on power-up",
    setting_bluetooth_call_attenuation: "Bluetooth call audio",
    dpi_separate_xy: "Separate X and Y",
    lift_off: "Lift-off (LOD)",
    lift_off_hint: "How high the mouse can be lifted before it stops tracking.",
    lift_off_auto_hint: "In automatic surface mode the mouse uses this distance only on a \
                         surface that it recognises.",
    lift_off_low: "Low",
    lift_off_medium: "Medium",
    lift_off_high: "High",
    surface: "Surface",
    surface_mode: "Mode",
    surface_auto: "Automatic",
    surface_gaming: "Gaming",
    surface_standard: "Standard",
    surface_help: "How the mouse reads the mouse pad.",
    stored_in_mouse: "Stored in the mouse.",
    main_buttons: "Main buttons (LIGHTFORCE)",
    main_buttons_short: "Main buttons",
    switches_hybrid: "Hybrid",
    switches_optical: "Optical only",
    switches_optical_short: "Optical",
    switches_help: "With \"Optical only\", the mechanical part of the switch is not used.",
    scroll_guard: "Ignore a single scroll step (BHOP)",
    scroll_guard_time: "Second step within (ms)",
    wheel_bhop: "Wheel (BHOP)",
    scroll_guard_help: "The first step counts only if a second one follows within this time.",
    rates_depend: "The available rates depend on the connection.",
    g_hub_running: "Logitech G HUB is running. MyGearPanel still works, but G HUB may overwrite \
                    these values.",
    g_hub_keeps_mouse: "Logitech G HUB is running. The mouse will go back to its own memory once \
                        you close it.",
    steelseries_gg_running: "SteelSeries GG is running. MyGearPanel still works, but \
                             SteelSeries GG may overwrite lighting and the OLED display.",
    turtle_beach_swarm_running: "Turtle Beach Swarm II is running. Only one program can talk to \
                                 the headset, so close it to use MyGearPanel.",
    icue_running: "Corsair iCUE is running. Only one program can control the device. \
                   Quit iCUE completely, also from its icon near the clock: closing its \
                   window is not enough.",
    dismiss: "Dismiss",
    setting_dpi: "sensitivity",
    setting_dpi_xy: "X/Y sensitivity",
    setting_polling_rate: "polling rate",
    setting_lift_off: "lift-off distance (LOD)",
    setting_surface: "surface mode",
    setting_switches: "LIGHTFORCE switch mode",
    setting_scroll_guard: "scroll step filter (BHOP)",
    setting_lighting: "lighting",
    setting_brightness: "brightness",
    setting_sleep: "sleep time",
    setting_debounce: "debounce level",
    setting_stored_light: "light effect",
    setting_key_colors: "key colors",
    setting_snap_tap: "Snap Tap pair",
    setting_all: "settings",
    failure_apply,
    failure_of_device,
    failure_restore,
    failure_read,
    failure_take_control: "MyGearPanel cannot control the device.",
    failure_release_control: "The device did not go back to its own memory.",
    failure_save: "Could not save the settings on the device.",
    failure_change_key: "Could not change what the key does.",
    reason_not_connected: "The device is asleep, off or out of range.",
    reason_timed_out: "The device did not answer in time.",
    reason_invalid_value: "The device cannot take this value; nothing was sent.",
    reason_unsupported: "The device does not have this setting.",
    reason_protocol: "The device answered with an error.",
    reason_transport: "Windows could not talk to the device.",
    reason_no_backup: "The settings of the device could not be saved first, so nothing was \
                       changed.",
    reason_changed_meanwhile: "The keys were changed meanwhile, so nothing was stored. Try again.",
    save_no_location: "The settings cannot be saved: Windows names no folder for them \
                       (APPDATA). They last until MyGearPanel closes.",
    save_failed: "Could not save the settings file. The values last until MyGearPanel closes.",
    file_damaged: "Some saved settings were damaged and are not used. Copy: \
                   %APPDATA%\\MyGearPanel",
    file_unreadable: "A settings file could not be read, so its settings are not used. The file \
                      stays in %APPDATA%\\MyGearPanel, at least as a copy.",
    worker_failed: "Could not start looking for devices. Restart MyGearPanel.",

    check_for_updates: "Check for updates",
    checking_for_updates: "Checking for updates...",
    check_again: "Check again",
    asking_github: "Asking GitHub Releases...",
    update_no_releases: "No releases have been published yet.",
    update_up_to_date: "MyGearPanel is up to date.",
    update_available,
    update_failed,
    cannot_run,
    runs_as_administrator: "MyGearPanel already runs as administrator, so its window cannot be shown from here. Open it with its icon near the clock.",
    update_and_restart: "Update and restart",
    downloading_update: "Downloading...",
    update_try_again: "Try again",
    update_progress,
    update_install_failed,
    update_installed,
    update_not_installed,

    gallery_title: "Component gallery",
    gallery_subtitle: "Every reusable element of mygearpanel-ui, with sample values",
    gallery_tabs: ["Overview", "Performance", "Lighting", "Buttons"],
    connection: "Connection",
    firmware_and_connection: "Firmware and connection",
    connection_and_settings: "Connection and settings",
    receiver: "Receiver",
    connection_wireless: "Wireless receiver",
    connection_bluetooth: "Bluetooth",
    connection_cable: "Cable",
    sensitivity: "Sensitivity",
    exact_value: "Exact value",
    values_kept_by_app: "MyGearPanel applies its values every time the mouse connects.",
    unit_dpi: "DPI",
    dpi_stage,
    dpi_hint: "Lower values give finer aim, higher values faster turns.",
    levels_help: "Up to five levels. The slider changes the chosen one.",
    hand_moves: "Hand moves 2.5 cm",
    of_screen: |percent| format!("about {percent}% of screen"),
    reach_help: "The bar is an estimate: pointer settings in Windows and games change the result.",
    add_level: "Add level",
    levels_full: "Up to 5 levels. Remove one to add another.",
    remove_level: |level| format!("Remove level {level}"),
    polling_rate: "Polling rate",
    unit_hz: "Hz",
    report_interval,
    polling_rate_hint: "Higher rates react sooner but give the processor more work.",
    polling_rate_battery_hint: "Higher rates react sooner but give the processor more work and \
                                shorten the battery life.",
    battery: "Battery",
    battery_time_left,
    discharging: "Discharging",
    headset: "Headset",
    charging: "Charging",
    charging_full_in,
    buttons: "Buttons",
    apply: "Apply",
    reset: "Reset",
    disabled: "Disabled",
    show_all_settings: "Show all settings",
    sensor: "Sensor",
    show_on_taskbar: "Show battery on the taskbar",
    low_battery_level: "Low battery level",
    low_battery_level_hint: "At this level you get a notification, and the battery on the \
                             taskbar turns red.",
    battery_low: "Low",
    time_left: "Time left",
    hours_of_use,
    lasts_until,
    lasts_until_tomorrow: "Lasts until tomorrow",
    lasts_over_a_month: "Lasts more than a month",
    until_weekdays: [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    battery_charges: "Charging",
    full_in,
    battery_full: "Fully charged",
    battery_full_hint: "It is on the cable",
    not_enough_data: "Not enough data yet",
    not_enough_data_hint: "It shows after a few hours of use",
    measured_of,
    full_battery,
    last_day: "24 hours",
    last_week: "7 days",
    last_month: "30 days",
    not_measured: "not measured",
    about_level,
    last_charge: "Last charge or swap",
    charged_to,
    no_charge_yet: "None seen yet",
    today: "Today",
    yesterday: "Yesterday",
    weekday_names: [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    months: [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    drain_rate: "Drain in use",
    percent_per_hour,
    now: "Now",
    weekdays: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
    background: "Background",
    close_to_tray: "Keep running when the window is closed",
    close_to_tray_hint: "MyGearPanel stays near the clock: as the battery of your devices or as an \
                         icon. Right-click it to exit.",
    start_with_windows: "Start with Windows",
    start_blocked: "Windows does not start MyGearPanel: it is switched off in the Windows settings.",
    open_startup_apps: "Open Windows settings",
    tray_open: "Open",
    tray_exit: "Exit",
    tray_more,
    low_battery_title: "Low battery",
    charge_cycles: "How long the battery lasted",
    since,
    days_long,
    hours_in_use,
    usually_lasts,
    charge_notice: "Notify when charged",
    charge_notice_off: "Off",
    charge_notice_at,
    charged_title: "You can unplug it now",
    charged_line,
    display: "Display",
    oled_display: "OLED display",
    oled_live_stats: "Show clock, battery and load on the display",
    oled_refresh_interval: "Refresh interval",
    oled_metrics: "Shown values (up to 4)",
    oled_metric_clock: "Clock",
    oled_metric_battery: "Battery",
    oled_metric_cpu_load: "CPU",
    oled_metric_ram: "RAM",
    oled_metric_gpu_temp: "GPU",
    oled_metric_now_playing: "Show currently playing track",
    oled_stay_light_hint: "The clock shows the time. A mouse, headset or keyboard icon shows the battery of \
                           that device; several devices take turns. A battery icon means that no battery \
                           level is known. The chip shows CPU load (and temperature when Windows reports it), \
                           the memory stick RAM usage, and the graphics card NVIDIA GPU load and temperature. \
                           While media is playing or paused, the current track replaces them.\nThe display \
                           is black while the computer is locked or asleep, and when you switch this off.",
    controlled_by_app: "MyGearPanel",
    settings_source: "Settings source",
    keyboard_memory: "Keyboard memory",
    mouse_memory: "Mouse memory",
    settings_source_hint: "MyGearPanel: what you set in the app works. Memory: what is stored in \
                           the device works. Switching deletes no profiles.",
    source_keys_hint: "While MyGearPanel controls the keyboard, it is told about every key press. \
                       It does not send or store them, except in macros you record. Some games do \
                       not allow programs that press keys. A shortcut lock that is on turns off \
                       when you switch.",
    memory_lights: "The keyboard uses the lighting in its own memory. These colors cannot be read.",
    memory_one_color: "The whole keyboard has the color chosen here.",
    memory_keys: "The keys do what is stored in the keyboard's memory.",
    memory_mouse: "The mouse uses the settings in its own memory.",
    control_from_app: "Control from MyGearPanel",
    held_back,
    first_control: "MyGearPanel now controls the lighting and keys. The keyboard's own profiles \
                    and macros are still in its memory.",
    first_control_lights: "MyGearPanel now controls the lighting. The keyboard's own colors are \
                           still in its memory.",
    use_keyboard_memory: "Use the keyboard's memory",
    use_mouse_memory: "Use the mouse's memory",
    keep_control: "OK",
    profile: "Profile",
    profile_named,
    add_profile: "Add profile",
    copy_of_profile,
    count_of,
    delete_profile,
    delete: "Delete",
    ask_delete_profile,
    keyboard_profiles_stay: "Profiles in the memory of the keyboard stay as they are.",
    keys: "Keys",
    wheel_volume: "Volume",
    wheel_tracks: "Tracks",
    wheel_scroll: "Scroll",
    wheel_scroll_sideways: "Scroll sideways",
    wheel_zoom: "Zoom",
    wheel_nothing: "Nothing",
    g_keys: "G keys",
    keys_hint: "Click a key on the drawing and choose what it does; a dot marks the keys you changed. Changes work only while MyGearPanel is running. G1 to G6 work as the keys F13 to F18 until you change them: no ordinary keyboard has these, so they are free for shortcuts in other programs. Programs that run as administrator receive neither the G keys nor the keys you changed. A macro presses the keys you recorded. They are saved as text in the settings file, so do not record passwords. Some games forbid macros. To choose what the shortcut lock covers, pick the padlock or another key that locks; if none does, give a key \"Shortcut lock\" under \"Keyboard\".",
    pick_a_key: "Click a key, the wheel or the padlock to change what it does.",
    choose_key_hint: "Now click the key that should be pressed.",
    key_cannot_be_chosen: "This key cannot be chosen. Click another one.",
    key_is_fixed: "Fn works inside the keyboard and cannot be changed.",
    roller_is_fixed: "The volume roller always changes the volume.",
    key_as_usual: "as usual",
    key_default: "Default",
    key_or_shortcut: "Key",
    key_media: "Media",
    key_keyboard: "Keyboard",
    key_mouse: "Mouse",
    mouse_left: "Left",
    mouse_right: "Right",
    mouse_middle: "Middle",
    mouse_back: "Back",
    mouse_forward: "Forward",
    mouse_wheel_up: "Wheel up",
    mouse_wheel_down: "Wheel down",
    mouse_wheel_left: "Wheel left",
    mouse_wheel_right: "Wheel right",
    mouse_double_click: "Double click",
    function_brighter: "Brighter",
    function_dimmer: "Dimmer",
    function_next_effect: "Next effect",
    function_next_color: "Effect color",
    function_faster: "Faster",
    function_slower: "Slower",
    function_speed: "Effect speed",
    function_light_off: "Lights off",
    function_battery: "Show battery",
    function_connect_again: "Connect again",
    function_lock_windows: "Windows lock",
    function_lock_command: "Mac lock",
    function_snap_tap: "Snap Tap on/off",
    function_maker_page: "Maker's page",
    layer_plain: "Without Fn",
    layer_with_fn: "With Fn",
    stored_keys_hint: "Click a key on the drawing and choose what it does. The keyboard remembers it, so it also works without MyGearPanel and on another computer. A dot marks the keys that do something else than usual.",
    stored_keys_snap_tap_hint: "Keys of a pair have no dot: you find them on the tab \"Snap Tap\".",
    stored_keys_fn_hint: "\"With Fn\" shows what the keys do while you hold Fn.",
    pick_a_stored_key: "Click a key to change what it does.",
    keys_cannot_change: "Keys cannot be changed now.",
    shortcuts_with_fn: "Shortcuts with Fn",
    all_shortcuts: "All shortcuts",
    pick_a_shortcut: "Click a key on the drawing to change its shortcut.",
    no_shortcuts: "No key does anything else with Fn.",
    no_shortcut: "no shortcut",
    cannot_be_changed: "The keyboard does not let you change this.",
    key_is_in_pair: "This key is in a pair. Separate the pair first.",
    open_snap_tap: "Open \"Snap Tap\"",
    open_keys: "Open \"Keys\"",
    work_unknown: "Something set in another program",
    unknown_work_is_lost: "If you change this, MyGearPanel cannot bring back what the key does now.",
    keyboard_reset: "Keyboard reset",
    keyboard_reset_warning: "Pressing it brings back the factory settings of the keyboard.",
    usual_after_reset: "Then the key works as usual. MyGearPanel cannot turn the reset on again.",
    turn_reset_off: "Turn the reset off",
    lock_may_stay_on: "If you change this while the Windows key is locked, it stays locked until you press another key with this function.",
    command_lock_may_stay_on: "If you change this while the Command key is locked, it stays locked until you press a key with this function again.",
    pairs_may_stay_off: "If you change this while Snap Tap is off, it stays off until you press another key with this function.",
    stored_keys_not_read: "The keys were not read yet.",
    stored_keys_not_read_open_again: "The keys were not read yet. If they do not appear, open this tab again.",
    stored_keys_not_read_asleep: "The keys were not read yet. Press a key to wake the keyboard.",
    mouse_work,
    pair_with,
    reset_off_then,
    press_modifiers: "Together with",
    press_key: "Key",
    wheel_turning: "Turning",
    wheel_pressing: "Pressing",
    key_macro: "Macro",
    macro_is_empty: "nothing recorded yet",
    record: "Record",
    stop_recording: "Stop",
    recording_hint: "Recording: press the keys, then click Stop with the mouse.",
    macro_recording: "Recording",
    macro_play: "Play",
    macro_more_keys,
    seconds,
    macro_playback: "Playback",
    macro_once: "Once",
    macro_while_held: "While held",
    macro_until_pressed: "Until pressed again",
    macro_hold: "Hold until pressed again",
    macro_times: "Several times",
    macro_hold_help: "“Hold until pressed again” presses each recorded key once and keeps it \
                      down until you press the key of the macro again. The time line and \
                      \"Play\" show the recording, not that the keys stay down.",
    macro_times_help: "“Several times” ends by itself. Press the key again to stop it earlier.",
    macro_games_help: "Some online games forbid several actions from one key press. Check \
                       the rules of the game before you use a macro there.",
    macro_pauses: "Pauses",
    macro_pauses_recorded: "As recorded",
    macro_pauses_fixed: "Fixed",
    macro_pick_hint: "Pick a bar to correct or remove it.",
    macro_remove_hint: "Pick a bar to remove it.",
    macro_held: "Held for",
    macro_pause_after: "Pause after",
    macro_remove: "Remove",
    macro_space: "Space",
    save_macro: "Save in the keyboard",
    macro_not_saved: "Not saved yet. The key plays it once it is in the keyboard.",
    macro_is_saved: "Saved in the keyboard",
    macros_saving: "Saving in the keyboard. This takes a few seconds.",
    macros_finishing: "Finishing the change. This takes a few seconds.",
    macros_removing: "Removing all macros. This takes a few seconds.",
    macro_too_long: "There is no room for this macro. Remove some of its keys, or give a key \
                     with another macro other work.",
    macros_are_full: "There is no room for another macro. Give a key with a macro other work.",
    macro_without_keys: "Nothing is left to save, and the key still plays its old macro. \
                         Record a new one, or choose \"Default\".",
    recording_was_full: "The recording ended because there is no more room.",
    recording_was_long: "The recording ended after one minute, the longest it can take.",
    recording_lost_window: "The recording ended because you left this window.",
    recording_was_left: "The recording ended because the page showed something else.",
    macro_not_stored: "The macro was not saved.",
    macros_not_changed: "That did not work.",
    macro_unknown_key: "The keyboard cannot press one of its keys.",
    macro_no_copy: "MyGearPanel could not write its own copy of it first.",
    key_does_nothing_now: "The key does nothing now.",
    macro_is_missing: "Missing macro",
    missing_macro_plays_all: "The macro of this key is not in the keyboard. Pressing the key \
                              plays every stored macro.",
    save_macro_again: "Save this macro again, or choose \"Default\".",
    record_macro_again: "Choose \"Default\", or record a new macro.",
    foreign_macro: "Macro of another program",
    foreign_macros: "Macros of another program",
    foreign_macros_text: "The keyboard has macros that MyGearPanel does not know, usually \
                          from another program, so it cannot show or keep them. To save your \
                          own, remove these first. They will be gone for good: no backup has \
                          them.",
    remove_all_macros: "Remove all macros",
    ask_remove_macros: "Remove all macros from the keyboard? No backup has them, so they \
                        cannot be brought back. Their keys work as usual then.",
    remove_for_good: "Remove for good",
    macros_unreadable: "The macros could not be read",
    macros_unreadable_text: "They are still in the keyboard. No macro can be saved until they \
                             are read.",
    macros_not_read: "The macros in the keyboard are being read.",
    macros_read_when_back: "The macros are read when the keyboard is back.",
    macros_unfinished: "A change was not finished",
    macros_unfinished_text: "A key can do nothing or type something wrong now. Choose \
                             \"Finish the change\" before you change any other key.",
    finish_macros: "Finish the change",
    removal_unfinished_text: "Not all macros were removed, so a key can do nothing or type \
                              something wrong now. Choose \"Finish removing\" before you \
                              change any key.",
    finish_removal: "Finish removing",
    macros_unclear_text: "Something else has changed the keyboard since then, so MyGearPanel \
                          cannot finish the change. A key can do nothing or type something \
                          wrong until you remove all macros.",
    keys_wait_for_macros: "A change of a macro was not finished. Finish it before you change \
                           a pair.",
    stored_macro_help: "The keyboard plays the macro itself, also when MyGearPanel is not running.",
    macro_draft_help: "What you do not save is gone when you exit MyGearPanel.",
    macro_stops_help: "A macro that plays stops when you open a page of this keyboard here.",
    macro_keys_help: "The Windows key, Alt + Tab and Ctrl + Alt + Del cannot be recorded. Do \
                      not record passwords: the macro is kept as text in a file on this \
                      computer and in the keyboard.",
    macro_bytes,
    macro_restart_help,
    choose_key: "Choose on the drawing",
    cancel: "Cancel",
    volume_up: "Louder",
    volume_down: "Quieter",
    play_pause: "Play / pause",
    previous_track: "Previous track",
    next_track: "Next track",
    next_profile: "Next profile",
    shortcut_lock: "Shortcut lock",
    shortcut_lock_what: "What it locks",
    shortcut_lock_hint: "The button with the padlock keeps these shortcuts from working, so a slip does not take you out of a game. While they are locked, the button is red. Press it again to unlock.",
    windows_key: "Windows key",
    group_letters: "Letters",
    group_arrows: "Arrows",
    group_function_keys: "F keys",
    group_digits: "Digits",
    group_edge: "Edge",
    key_colors_hint: "Click keys on the drawing, or drag a frame over them, and choose a color. \
        Click a key again to drop it; a frame that starts on a selected key drops too. The arrow keys, Space and Esc work as well. When nothing is selected, the color is for the whole \
        keyboard, but keys with a color of their own keep it until you clear them. \
        After a restart, the color that most keys have counts as the color of the whole keyboard. \
        A group selects only its own keys; for several groups, drag a frame or click keys. \
        Under \"Colors\" the drawing always shows your own colors; the effect plays under \"Effect\".",
    whole_keyboard: "Whole keyboard",
    parts_selected,
    several_colors: "Several colors",
    effect: "Effect",
    effect_static: "Static",
    effect_breathing: "Breathing",
    effect_color_cycle: "Color cycle",
    effect_wave: "Wave",
    effect_key_glow: "Key glow",
    effect_ripple: "Ripple",
    effect_rain: "Rain",
    effect_sweep: "Sweep",
    effect_spiral: "Spiral",
    effect_twinkle: "Twinkle",
    effect_fire: "Fire",
    effect_aurora: "Aurora",
    effect_gradient: "Gradient",
    effect_heat_map: "Heat map",
    effect_sparks: "Sparks",
    effect_music: "Music",
    effect_static_hint: "The keys keep the colors that you choose under \"Colors\". Nothing moves.",
    effect_breathing_hint: "Your colors get darker and brighter in turn, but never go out. The effect runs by itself.",
    effect_color_cycle_hint: "All keys have the same color, which slowly goes through the whole rainbow. The effect runs by itself and covers your colors.",
    effect_wave_hint: "Colors flow over the keyboard in the chosen direction: the whole rainbow, or two that you pick. The effect runs by itself and covers your colors.",
    effect_key_glow_hint: "A pressed key lights up in the effect color and goes back to yours. The speed decides how long it takes to fade.",
    effect_ripple_hint: "A ring in the effect color spreads from a pressed key and soon fades.",
    effect_rain_hint: "Drops in two colors fall over your colors from top to bottom. The effect runs by itself.",
    effect_sweep_hint: "A line in the effect color goes over your colors, from left to right and back. The effect runs by itself.",
    effect_spiral_hint: "Colors turn around the middle of the keyboard: the whole rainbow, or two that you pick. The effect runs by itself and covers your colors.",
    effect_twinkle_hint: "Single keys softly take one of two colors and go back to yours. The effect runs by itself.",
    effect_fire_hint: "Flames rise from the bottom of the keyboard. The first color is the flame, the second one its hottest places. The effect runs by itself and covers your colors.",
    effect_aurora_hint: "Wide bands of light drift slowly over the keyboard, like northern lights in the sky: in two colors that you pick, or in the whole rainbow. The effect runs by itself and covers your colors.",
    effect_gradient_hint: "One color passes softly into another in the chosen direction. The effect stands still and covers your colors.",
    effect_heat_map_hint: "The more often you press a key, the closer it gets to the color \"Pressed often\". An unused key cools down and has your color again after about a minute at most.",
    effect_sparks_hint: "Sparks fly from a pressed key: in the first color near it, in the second one further away.",
    effect_music_hint: "Follows the sound that the computer plays (hence the note): bars over the keys show low tones on the left, high tones on the right.\nNo microphone is used, and nothing of the sound is saved or sent.\nWithout sound the keys show your own colors, dimmed, and the drawing shows an example until something plays.",
    follows_keys_hint: "Answers the keys you press (hence the small keyboard).",
    typed_keys_hint: "Nothing you type is saved. The drawing shows an example until you press a key in this window. It never shows what you type in other windows: after such typing it waits until the effect has left the keys.",
    effects_hint: "The sign on a tile says what drives the effect: the small keyboard means the keys you press, the note the sound of the computer. An effect with an \"i\" runs by itself or stands still.\nRest the mouse on a sign or click it to read about the effect. Without a mouse: press the right arrow key on a tile, then Space.",
    effects_lights_hint: "The sign on a tile says what drives the effect: the note means the sound of the computer, and an \"i\" means the effect runs by itself or stands still.\nRest the mouse on a sign or click it to read about the effect. Without a mouse: press the right arrow key on a tile, then Space.",
    effects_all: "All",
    effects_own: "On their own",
    effects_keys: "Keys",
    effects_sound: "Sound",
    effects_search: "Find an effect",
    effects_show_all: |count| format!("Show all ({count})"),
    effects_show_fewer: "Show fewer",
    effects_none: "No such effect.",
    effect_stars: "Stars",
    effect_snow: "Snow",
    effect_tilt: "Slanted stripes",
    effect_fountain: "Fountain",
    effect_curtain: "Curtain",
    effect_rotating: "Rotating",
    effect_pulsating: "Pulsating",
    effect_flowing: "Flowing",
    effect_shuttle: "There and back",
    effect_colorful: "Colorful",
    effect_key_light: "Key lights up",
    effect_key_dark: "Key goes dark",
    effect_along_row: "Along the row",
    effect_two_bars: "Two bars",
    stored_static_hint: "The keys light up evenly. Nothing moves.",
    stored_wave_hint: "Columns of color flow over the keyboard to the chosen side. With one color, a darker column moves over the lit keys.",
    stored_breathing_hint: "The whole keyboard slowly goes dark and comes back. In the rainbow, every breath has the next color.",
    stored_color_cycle_hint: "All keys have the same color, which slowly goes through the whole rainbow.",
    stored_stars_hint: "Single keys dim a little and come back, very calmly. In the rainbow, single keys take a strong color among pale ones.",
    stored_snow_hint: "Flakes of light fall from the top row to the bottom one and fade behind them.",
    stored_tilt_hint: "Slanted stripes of light move over the keyboard to the chosen side.",
    stored_fountain_hint: "Rings grow from the keys 9 and O to the edges: in all colors, or as a darker ring over the lit keys.",
    stored_curtain_hint: "Rows of color move down or up. With one color, a darker row moves over the lit keys.",
    stored_rotating_hint: "Colors turn around the middle of the keyboard like a wheel, in the chosen direction. With one color, a darker part turns over the lit keys.",
    stored_pulsating_hint: "Darker spots run from the middle to both sides, in the upper and the lower rows in turn.",
    stored_flowing_hint: "One light runs along the rows of a dark keyboard, one row after the other, in the chosen direction.",
    stored_shuttle_hint: "Two bars of light start at the left and the right edge, pass through each other in the middle and go back. In the rainbow, all keys are lit and the colors run together and apart.",
    stored_colorful_hint: "Every key has its own color and goes through all of them.",
    stored_key_light_hint: "The keyboard is dark. A pressed key lights up and slowly fades.",
    stored_key_dark_hint: "All keys are lit. A pressed key goes dark and slowly comes back.",
    stored_rings_hint: "The keyboard is dark. A ring of light grows from a pressed key.",
    stored_along_row_hint: "The keyboard is dark. From a pressed key, light runs along its row to both sides.",
    stored_two_bars_hint: "The keyboard is dark. From a pressed key, two bars as high as the keyboard run to the left and to the right.",
    stored_runs_hint: "Runs in the keyboard, also without MyGearPanel.",
    stored_example_hint: "The drawing shows an example, not what you type.",
    stored_effects_hint: "The keyboard runs these effects itself, also without MyGearPanel, and blinks once at every change. At a brightness of 0% the light is off.\nA color that you choose with Fn shows here within a few seconds, or once you open this page again. The keyboard does not tell a color that another program or computer has set, so you see the old one here until you choose a color.\nThe small keyboard on a tile means that the effect answers the keys you press. Rest the mouse on a sign or click it to read about the effect. Without a mouse: press the right arrow key on a tile, then Space.",
    stored_color_unknown: "The keyboard does not tell its color. Choose one, and the other options work again.",
    stored_key_colors: "The keyboard shows the colors of its keys now. An effect takes their place, but they stay stored: turn them on again under \"Colors\".",
    stored_shows_effect,
    stored_shows_nothing: "The light of the keyboard is off now.",
    stored_shows_unknown: "The keyboard shows a light now that MyGearPanel does not know.",
    stored_colors_wait: "It shows these colors when you turn them on or choose a color.",
    stored_no_colors: "No key has a color yet. Choose one, and the keyboard shows it.",
    stored_color_lost: "The color of the effect is then lost, because the keyboard does not tell it.",
    turn_on: "Turn on",
    stored_light_unknown: "The keyboard shows a light that MyGearPanel does not know. Choose an effect or a color to replace it.",
    stored_one_color: "One color",
    take_color: "From a key",
    take_color_hint: "Click a key",
    clear_own_keys: "Clear own keys",
    changes_all_keys: "Changes all keys",
    blend_add: "Add color",
    blend_remove: "Remove color",
    blend_across: "Across",
    blend_down: "Down",
    blend_diagonal: "Diagonal",
    blend_from_middle: "From the middle",
    theme_sunset: "Sunset",
    theme_ocean: "Ocean",
    theme_forest: "Forest",
    theme_lava: "Lava",
    theme_neon: "Neon",
    theme_own: "Own",
    direction_counterclockwise: "Counterclockwise",
    direction_clockwise: "Clockwise",
    effect_speed: "Speed",
    speed_slow: "Slow",
    speed_normal: "Normal",
    speed_fast: "Fast",
    effect_direction: "Direction",
    direction_right: "Right",
    direction_left: "Left",
    direction_up: "Up",
    direction_down: "Down",
    effect_colors: "Colors",
    wave_rainbow: "Rainbow",
    wave_two_colors: "Two colors",
    color_to_change: "Color to change",
    effect_color: "First color",
    effect_second_color: "Second color",
    color_of_rare_keys: "Pressed rarely",
    color_of_frequent_keys: "Pressed often",
    color_of_bar_bottom: "Bar bottom",
    color_of_bar_top: "Bar top",
    edge_lights: "Edge, logo and wheel",
    edge_own_colors: "Own colors",
    edge_like_keys: "Like the keys",
    indicators: "Indicators",
    indicators_hint: "An indicator is a key that shows a state, over your colors and effects. The Caps Lock key is white while capital letters are on; among white keys it does not stand out. The padlock is red while the shortcuts are locked. If something else switches Caps Lock, such as another keyboard or program, this keyboard notices it the next time you press its own Caps Lock key.",
    part_profile: "Profile",
    part_wheel_ring: "Ring",
    part_lock: "Lock",
    part_logo: "Logo",
    part_calculator: "Calculator",
    part_mute: "Mute sound",
    part_stop: "Stop",
    part_previous: "Prev",
    part_play: "Play",
    part_next: "Next",
    part_volume_roller: "Volume roller",
    deselect: "Deselect",
    deselect_count,
    undo: "Undo",
    back_to: |setting, value| format!("Back to: {setting}, {value}"),
    switch_on: "on",
    switch_off: "off",
    lighting: "Lighting",
    lighting_onboard: "From memory",
    lighting_static: "Static color",
    lighting_presets: "Preset colors",
    lighting_last_colors: "Last used",
    lighting_brightness: "Brightness",
    color_off: "Off",
    lighting_hint: "“From memory” keeps the lighting that is stored in the keyboard. Brightness \
                    scales the static color.",
    help_for,
    profile_options: "Profile options",
    drawing_of,
    level_of,
    color: "Color",
    color_brightness: "Color brightness",
    color_names: [
        "red",
        "orange",
        "yellow",
        "green",
        "light blue",
        "blue",
        "purple",
        "white",
    ],
    clear_text: "Clear text",
    connected: "Connected",
    recording_ended: "Recording ended",
    spoken_months: [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    gradient_colors: "Gradient colors",
    gradient_handle,
    edge_light,
    chart_told,
    macro_line: "Timeline of the macro",
    macro_told,
    punctuation_names: [
        "Backtick",
        "Minus",
        "Equals",
        "Left bracket",
        "Right bracket",
        "Backslash",
        "Semicolon",
        "Apostrophe",
        "Comma",
        "Period",
        "Slash",
        "Asterisk",
        "Plus",
    ],
    in_words,
    levels_told,
    period_to: "to",
    macro_picked,
};

fn profile_named(name: &str) -> String {
    format!("Profile {name}")
}

fn copy_of_profile(name: &str) -> String {
    format!("Copy of profile {name}")
}

fn count_of(count: usize, most: usize) -> String {
    format!("{count} of {most}")
}

fn delete_profile(name: &str) -> String {
    format!("Delete profile {name}")
}

fn ask_delete_profile(name: &str) -> String {
    format!("Delete profile {name}? Its colors, keys and macros are gone for good.")
}

fn stored_shows_effect(effect: &str) -> String {
    format!("The keyboard shows the effect \"{effect}\" now.")
}

fn backup_saved_on(day: &str) -> String {
    format!("Saved on {day}")
}

fn backup_kept_macros(count: usize) -> String {
    format!("Keys that play a macro now and keep it: {count}.")
}

fn backup_lost_pairs(count: usize) -> String {
    format!("Keys whose pair does not come back, because the other key plays a macro: {count}.")
}

fn backup_lost_macros(count: usize) -> String {
    format!("Keys that had a macro, which no backup holds, and will work as usual: {count}.")
}

fn parts_selected(count: usize) -> String {
    format!("Selected: {count} ✕")
}

fn tray_more(count: usize) -> String {
    format!("+{count} more")
}

fn battery_not_connected(name: &str, percent: u8) -> String {
    format!("{name}: not connected, last {percent}%")
}

fn gain(tenths: i32) -> String {
    crate::gain(tenths, '.')
}

fn frequency(hertz: u16) -> String {
    crate::frequency(hertz, '.')
}

fn low_battery_badge(percent: u8) -> String {
    format!("Low battery, {percent}%")
}

fn low_battery_told(percent: u8) -> String {
    format!("Battery: low, {percent}%")
}

fn deselect_count(count: usize) -> String {
    format!("Deselect, {count} selected")
}

fn battery_last(percent: u8) -> String {
    format!("last {percent}%")
}

fn battery_level(percent: u8, charging: bool) -> String {
    if charging {
        format!("{percent}%, charging")
    } else {
        format!("{percent}%")
    }
}

fn failure_apply(setting: &str) -> String {
    format!("Could not change the {setting}.")
}

fn failure_of_device(name: &str, text: &str) -> String {
    format!("{name}: {text}")
}

fn failure_restore(setting: &str) -> String {
    format!("Could not restore the saved {setting}.")
}

fn failure_read(setting: &str) -> String {
    format!("Could not read the {setting}.")
}

fn update_available(version: &str) -> String {
    format!("MyGearPanel {version} is available.")
}

fn cannot_run(reason: &str) -> String {
    format!("MyGearPanel cannot run:\n{reason}")
}

fn update_failed(reason: &str) -> String {
    format!("Could not check for updates: {reason}")
}

fn update_progress(version: &str, percent: u8) -> String {
    format!("Downloading MyGearPanel {version}: {percent}%")
}

fn update_install_failed(reason: &str) -> String {
    format!("Could not update: {reason}")
}

fn update_installed(version: &str) -> String {
    format!("MyGearPanel was updated to {version}.")
}

fn update_not_installed(version: &str) -> String {
    format!("Could not install MyGearPanel {version}. This version keeps working.")
}

fn dpi_stage(stage: usize, count: usize) -> String {
    format!("Stage {stage} of {count}")
}

fn report_interval(ms: f64) -> String {
    format!("A report every {ms} ms")
}

fn hours_of_use(hours: u32) -> String {
    match hours {
        0 => "Less than 1 h of use".to_owned(),
        _ => format!("About {hours} h of use"),
    }
}

fn lasts_until(day: &str) -> String {
    format!("Lasts until {day}")
}

fn about_level(level: f32) -> String {
    format!("about {level:.0}%")
}

fn measured_of(points: u32, needed: u32) -> String {
    format!("Measured {points} of {needed}% of use")
}

fn full_battery(hours: u32) -> String {
    format!("Full battery: about {hours} h")
}

fn full_in(hours: u32) -> String {
    format!("Full in about {}", self::hours(hours))
}

fn charged_to(day: &str, percent: u8) -> String {
    format!("{day}, to {percent}%")
}

fn since(day: &str) -> String {
    format!("Since {day}")
}

fn days_long(days: u32) -> String {
    match days {
        0 => "Less than a day".to_owned(),
        1 => "1 day".to_owned(),
        _ => format!("{days} days"),
    }
}

fn hours_in_use(hours: u32, is_complete: bool) -> String {
    match (hours, is_complete) {
        (0, _) => "less than 1 h of use".to_owned(),
        (_, true) => format!("{hours} h of use"),
        (_, false) => format!("at least {hours} h of use"),
    }
}

fn usually_lasts(days: u32) -> String {
    format!("A full battery usually lasts {}", days_long(days))
}

fn charge_notice_at(percent: u8) -> String {
    format!("At {percent}%")
}

fn charged_line(name: &str) -> String {
    format!("{name}: charged")
}

fn tested_keys(tested: usize, all: usize) -> String {
    format!("Tested: {tested} of {all}")
}

fn double_presses(keys: &str) -> String {
    format!("Double presses: {keys}")
}

fn no_press_seen(keys: &str) -> String {
    format!("No press seen: {keys}")
}

fn more_keys(count: usize) -> String {
    format!("and {count} more")
}

fn keys_cannot_be_tested(keys: &str) -> String {
    format!("Cannot be tested: {keys}.")
}

fn keys_not_at_default(keys: &str) -> String {
    format!("Not tested: {keys}. Choose \"Default\" to test.")
}

fn keys_need_control(keys: &str) -> String {
    format!("Only while MyGearPanel controls the keyboard: {keys}.")
}

fn held_back(app: &str) -> String {
    format!("{app} is running. MyGearPanel will control the keyboard once you close it.")
}

fn keys_by_signal(keys: &str) -> String {
    format!("Signal only, no double presses: {keys}.")
}

fn turn_seen(name: &str, ways: &str) -> String {
    format!("{name}, seen: {ways}.")
}

fn turn_missing(ways: &str) -> String {
    format!("Missing: {ways}.")
}

fn turn_misses(ways: &str) -> String {
    format!("missing: {ways}")
}

fn turn_jumps(name: &str, one: &str, other: &str) -> String {
    format!("{name} jumps: {one} and {other}")
}

fn more_keys_without_dot(count: usize) -> String {
    format!("and {count} more, without a dot on the drawing")
}

fn macro_more_keys(count: usize) -> String {
    format!("and {count} more")
}

fn macro_bytes(used: usize, room: usize) -> String {
    format!("{used} of {room} bytes")
}

fn macro_restart_help(millis: u32) -> String {
    format!(
        "Played several times or until you press the key again, it starts over after about \
         {millis} ms, whatever the pauses are."
    )
}

fn seconds(millis: u32) -> String {
    format!("{} s", crate::seconds(millis, '.'))
}

fn percent_per_hour(tenths: u32) -> String {
    format!("{}% per hour", crate::decimal(tenths, '.'))
}

fn mouse_work(name: &str) -> String {
    format!("Mouse: {name}")
}

fn pair_with(key: &str) -> String {
    format!("Pair with {key}")
}

fn reset_off_then(key: &str) -> String {
    format!("Then Fn+{key} works as {key}. MyGearPanel cannot turn the reset on again.")
}

fn key_pair(first: &str, second: &str) -> String {
    format!("{first} and {second}")
}

fn pair_hold(first: &str, second: &str) -> String {
    format!("Hold {first} or {second}")
}

fn pair_hold_neither(first: &str, second: &str) -> String {
    format!("Hold {first} or {second}. Both give nothing.")
}

fn pair_gets(key: &str) -> String {
    format!("The game gets {key}")
}

fn pair_gets_both(first: &str, second: &str) -> String {
    format!("The game gets {first} and {second}")
}

fn press_to_switch_on(shortcut: &str) -> String {
    format!("Press {shortcut} to switch it on.")
}

fn press_to_switch_off(shortcut: &str) -> String {
    format!("Press {shortcut} to switch it off.")
}

fn help_for(title: &str) -> String {
    format!("Help: {title}")
}

fn gradient_handle(number: usize, count: usize, color: &str) -> String {
    format!("Color {number} of {count}, {color}")
}

fn edge_light(number: usize) -> String {
    format!("Edge light {number}")
}

fn chart_told(now: Option<u8>, lowest: u8, from: &str, to: &str) -> String {
    let now = now.map_or_else(String::new, |now| format!("now {now}%, "));
    format!("{now}lowest {lowest}%, from {from} to {to}")
}

fn macro_told(keys: &[&str], more: usize, millis: u32) -> String {
    let mut told = format!("keys: {}", keys.join(", "));
    if more > 0 {
        told = format!("{told} and {more} more");
    }
    let shown = crate::seconds(millis, '.');
    let time = shown.strip_suffix(".00").unwrap_or(&shown);
    let unit = if time == "1" { "second" } else { "seconds" };
    format!("{told}; {time} {unit}")
}

fn in_words(shown: &str) -> String {
    shown.to_owned()
}

fn levels_told(from: u8, to: u8) -> String {
    format!("from {from}% to {to}%")
}

fn macro_picked(number: usize, count: usize, key: &str) -> String {
    format!("press {number} of {count}, {key}")
}

fn drawing_of(name: &str) -> String {
    format!("Drawing: {name}")
}

fn level_of(level: usize, count: usize) -> String {
    format!("Level {level} of {count}")
}

fn press_shortcut(shortcut: &str) -> String {
    format!("Press {shortcut}.")
}

fn press_to_know(shortcut: &str) -> String {
    format!("Press {shortcut} and you will see here whether it is on.")
}

fn pair_always(key: &str) -> String {
    format!("Always {key}")
}

fn key_does_something_else(key: &str) -> String {
    format!("The key {key} does something else, so it cannot be in a pair.")
}

fn key_cannot_be_paired(key: &str) -> String {
    format!("The key {key} cannot be in a pair.")
}

fn no_room_for_pairs(most: u8) -> String {
    format!("The keyboard stores no more than {most} pairs. Separate one to make a new one.")
}

fn left_key(key: &str) -> String {
    format!("Left {key}")
}

fn right_key(key: &str) -> String {
    format!("Right {key}")
}

fn battery_time_left(hours: u32) -> String {
    format!("About {} left", self::hours(hours))
}

fn charging_full_in(hours: u32) -> String {
    format!("Charging, full in about {}", self::hours(hours))
}

/// Returns `count` followed by "hour" or "hours".
fn hours(count: u32) -> String {
    let unit = match Language::English.plural(count.into()) {
        PluralCategory::One => "hour",
        PluralCategory::Few | PluralCategory::Many | PluralCategory::Other => "hours",
    };
    format!("{count} {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_picks_singular_only_for_one() {
        assert_eq!(hours(1), "1 hour");
        assert_eq!(hours(2), "2 hours");
        assert_eq!(hours(0), "0 hours");
    }

    #[test]
    fn report_interval_keeps_decimal_point() {
        let text = report_interval(0.5);

        assert_eq!(text, "A report every 0.5 ms");
    }
}
