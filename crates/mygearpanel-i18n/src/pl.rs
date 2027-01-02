//! Polish texts.

use crate::{Language, PluralCategory, Strings};

/// Every text in Polish.
pub(crate) const PL: Strings = Strings {
    desk: "Biurko",
    open_device: |name| format!("Otwórz {name}"),
    mouse: "Mysz",
    keyboard: "Klawiatura",
    bar_error: "Błąd",
    bar_in_use: "Zajęte",
    bar_restarting: "Restart",
    bar_offline: "Rozłączone",
    bar_wireless: "Radio",
    microphone_is_muted: "Mikrofon wyciszony",
    connect_device: "Podłącz urządzenie",
    no_devices_hint: "Obsługiwana mysz, klawiatura lub słuchawki pojawią się tutaj same.",
    supported_devices: "Obsługiwane urządzenia",
    about: "O programie",
    about_description: "Jedna lekka aplikacja do ustawień myszy, klawiatury i słuchawek, \
                        bez względu na producenta. Otwarte oprogramowanie na licencji \
                        GPL-3.0-or-later.",
    open_log_folder: "Otwórz folder z logami",
    language: "Język",
    settings: "Ustawienia",
    updates: "Aktualizacje",

    searching_devices: "Szukanie urządzeń...",
    not_connected: "Brak połączenia",
    restarting: "Uruchamia się ponownie…",
    in_use: "Używane przez inny program",
    not_connected_hint: "Urządzenie jest uśpione, wyłączone albo poza zasięgiem. Te wartości \
                         zostaną ustawione, gdy znów się połączy.",
    buttons_left_out: "Przyciski działają fabrycznie. Twoje przypisania są nadal w myszy.",
    battery_level,
    battery_not_connected,
    battery_last,
    low_battery_badge,
    low_battery_told,
    not_answering: "Nie odpowiada",
    press_any_key: "naciśnij dowolny klawisz",
    move_mouse: "porusz myszą",
    switch_on_headset: "włącz słuchawki",
    turn_on_headset: "Włącz słuchawki, aby zmienić ustawienia.",
    headset_silent: "Słuchawki nie odpowiadają: są wyłączone, poza zasięgiem albo połączone \
                     z odbiornikiem innego komputera. W tym ostatnim wypadku wyłącz je i włącz \
                     ponownie, gdy tamten komputer jest wyłączony albo jego odbiornik odłączony.",
    values_kept_by_headset: "Zapisane w słuchawkach",
    connect_keyboard: "Klawiatura nie jest podłączona.",
    keyboard_asleep: "Klawiatura nie odpowiada: śpi, jest wyłączona, poza zasięgiem, odłączona \
                      albo na innym połączeniu. Naciśnij dowolny klawisz lub sprawdź \
                      przełącznik.",
    keyboard_on_bluetooth: "Podłącz kabel albo odbiornik, żeby zmienić ustawienia. To, co \
                            klawiatura ma zapisane, dalej działa.",
    charging_not_told: "Na Bluetooth klawiatura nie podaje, czy się ładuje. Wykres pokaże \
                        ładowanie, gdy poziom wzrośnie.",
    values_kept_by_keyboard: "Zapisane w klawiaturze",
    keyboard_rate_hint: "Po zmianie klawiatura rozłącza się na około sekundę.",
    high_rate_hint: "Wysoka częstotliwość bardziej obciąża procesor.",
    sleep: "Usypianie",
    sleep_after: "Po bezczynności (min)",
    sleep_help: "Gdy nic nie piszesz przez ten czas, klawiatura gasi światło i zasypia. Budzi ją \
                 dowolny klawisz. Nowy czas liczy się od następnego naciśnięcia klawisza.",
    sleep_never_hint: "Bez usypiania bateria szybciej się rozładuje.",
    snap_tap: "Snap Tap",
    snap_tap_title: "Snap Tap (SOCD)",
    new_pair: "Nowa para",
    snap_tap_help: "Gdy trzymasz oba klawisze pary, klawiatura wysyła tylko jeden z nich albo \
                     żaden. W grach pozwala to szybciej zmienić kierunek. Inni nazywają to \
                     SOCD. Żeby zrobić własną parę, kliknij „Nowa para”, a potem dwa \
                     klawisze. Snap Tap włącza i wyłącza Fn+S, chyba że zmienisz to \
                     w zakładce „Klawisze”. Klawiatura tylko wtedy mówi, czy jest włączony, \
                     więc stan tutaj jest błędny, jeśli przełączono go przy zamkniętym \
                     MyGearPanel.",
    no_key_pairs: "Nie ma jeszcze par. Na początek dobre są klawisze ruchu w lewo i w prawo.",
    key_pair,
    while_both_are_held: "Gdy trzymasz oba, działa:",
    separate_keys: "Rozłącz",
    pair_latest: "Ostatni",
    pair_always,
    pair_neither: "Żaden",
    pair_hold,
    pair_hold_neither,
    pair_gets,
    pair_gets_both,
    pair_gets_nothing: "Gra nie dostaje nic",
    pair_warning: "Niektóre gry i turnieje zabraniają takich par.",
    pick_two_keys: "Kliknij dwa klawisze, które mają się wykluczać.",
    pick_second_key: "i … kliknij drugi klawisz.",
    key_does_something_else,
    key_cannot_be_paired,
    no_room_for_pairs,
    pairs_not_read: "Pary nie są jeszcze odczytane.",
    pairs_not_read_open_again: "Pary nie są jeszcze odczytane. Jeśli się nie pojawią, otwórz tę \
                                zakładkę jeszcze raz.",
    pairs_not_read_asleep: "Pary nie są jeszcze odczytane. Naciśnij klawisz, żeby obudzić \
                            klawiaturę.",
    pair_stored_in_part: "Ta para zapisała się tylko częściowo. Rozłącz klawisze i połącz je \
                          jeszcze raz.",
    snap_tap_on: "Włączony",
    snap_tap_off: "Wyłączony",
    snap_tap_not_known: "Stan nieznany",
    press_to_switch_on,
    press_to_switch_off,
    press_to_know,
    both_keys_arrive: "Docierają oba klawisze: Snap Tap jest chyba wyłączony.",
    press_shortcut,
    snap_tap_without_key: "Żaden klawisz z Fn go nie przełącza. Możesz nadać tę funkcję w zakładce „Klawisze”.",
    left_key,
    right_key,
    up_arrow_key: "Strzałka w górę",
    down_arrow_key: "Strzałka w dół",
    left_arrow_key: "Strzałka w lewo",
    right_arrow_key: "Strzałka w prawo",
    debounce: "Filtr drgań",
    debounce_of_all_keys: "Filtr drgań całej klawiatury",
    debounce_help: "Zużyty przełącznik może zgłosić jedno naciśnięcie dwa razy. Wyższy poziom ma \
                    to odfiltrować, ale klawisze mogą reagować odrobinę później. Poziomy ustalił \
                    producent; przy krótkich naciśnięciach nie udało się zmierzyć różnicy.",
    key_test: "Test klawiszy",
    key_test_hint: "Znajdź klawisz, który nie działa albo pisze podwójnie.",
    start_key_test: "Zacznij test",
    end_key_test: "Zakończ",
    key_test_how: "Naciśnij każdy klawisz kilka razy. Przytrzymaj Esc 2 sekundy i puść, aby zakończyć.",
    key_test_how_with_roller: "Naciśnij każdy klawisz kilka razy. Rolką najpierw ścisz. Przytrzymaj Esc 2 sekundy i puść, aby zakończyć.",
    key_test_paused: "Przerwa: kliknij to okno, żeby wrócić do testu.",
    tested_keys,
    double_presses,
    no_double_presses: "Podwójne naciśnięcia: brak",
    no_key_typed_twice: "W tym teście żaden klawisz nie pisał podwójnie.",
    no_press_seen,
    more_keys,
    more_keys_without_dot,
    key_tested: "sprawdzony",
    key_tested_by_signal: "sprawdzony, tylko sygnał",
    key_typed_twice: "podwójne naciśnięcie",
    key_cannot_be_tested: "nie da się sprawdzić",
    key_not_seen: "bez reakcji",
    keys_cannot_be_tested,
    keys_not_at_default,
    keys_need_control,
    keys_by_signal,
    turn_right: "w prawo",
    turn_left: "w lewo",
    turn_press: "naciśnięcie",
    turn_quieter: "ciszej",
    turn_louder: "głośniej",
    turn_seen,
    turn_missing,
    turn_misses,
    turn_how: "Kręć powoli, z przerwą między kierunkami.",
    roller_quiet_first: "Rolka zmienia głośność: najpierw ścisz, potem podgłośnij.",
    turn_jumps,
    turn_jumps_heard: "skacze",
    key_test_wheel_help: "„Skacze”: kręcisz w jedną stronę, a sygnał idzie w obie.",
    key_test_untried_help: "Rolki i klawisza multimedialnego nikt jeszcze nie sprawdził na prawdziwej klawiaturze. Brak reakcji nie musi oznaczać usterki.",
    key_test_roller_help: "Naciśnięcia rolki test nie sprawdza.",
    key_test_play_help: "Klawisz odtwarzania może włączyć muzykę.",
    key_test_help: "Naciskaj spokojnie, po jednym klawiszu. Jedno podwójne naciśnięcie sprawdź \
                    jeszcze raz: mogło wyjść z szybkiego stukania. Klawisze innej klawiatury też \
                    się liczą.\nZablokowanego klawisza Windows test nie widzi. Głośność zmienia się w \
                    czasie testu. Nic nie jest zapisywane.",
    key_test_debounce_help: "Na podwójne naciśnięcia pomaga wyższy filtr drgań.",
    backup: "Kopia ustawień",
    backup_help: "MyGearPanel zapisuje ustawienia urządzenia, zanim zmieni je pierwszy raz, i nigdy nie nadpisuje tego pliku. Tutaj można je przywrócić.",
    backup_help_macros: "Kopia nie zawiera makr.",
    backup_none: "Jeszcze jej nie ma. MyGearPanel zrobi ją sam przed pierwszą zmianą.",
    backup_unreadable: "Plik jest uszkodzony albo nie da się go odczytać, więc nie ma czego przywrócić. MyGearPanel go nie zmienia.",
    backup_saved: "Zapisana",
    backup_key_colors: "Kolory klawiszy",
    backup_part_saved: "Jest w kopii",
    backup_part_same: "Bez różnic",
    backup_part_stays: "Zostaje bez zmian",
    backup_part_differs: "Teraz inaczej",
    backup_part_waiting: "Czeka",
    backup_part_writing: "Przywracanie…",
    backup_part_restored: "Przywrócone",
    backup_part_missing: "Nieprzywrócone",
    backup_compare: "Porównaj",
    backup_restore: "Przywróć",
    backup_compare_hint: "Najpierw porównaj: zobaczysz różnice, a nic się nie zmieni.",
    backup_comparing: "Porównywanie…",
    backup_replaces: "To zastąpi obecne ustawienia w zaznaczonych częściach.",
    backup_is_same: "Wszystko jest jak w kopii.",
    backup_nothing_to_restore: "Nie ma nic do przywrócenia.",
    backup_restoring: "Przywracanie… Nie odłączaj urządzenia.",
    backup_restored: "Ustawienia z kopii wróciły.",
    backup_restored_but: "Przywrócono, poza tym, co opisano wyżej.",
    backup_not_compared: "Nie udało się porównać kopii.",
    backup_not_restored: "Nie wszystko udało się przywrócić.",
    backup_unfinished_macros: "Zmiana makr została przerwana. Najpierw dokończ ją w zakładce „Klawisze”.",
    backup_macros_not_known: "MyGearPanel nie może odczytać swojego pliku z makrami.",
    backup_curve_changed: "Korektor został w międzyczasie zmieniony, więc pozostaje bez zmian.",
    backup_not_kept: "Urządzenie przyjęło ustawienia, ale teraz ma inne.",
    backup_leaves_out_reset: "Skrót przywracania ustawień fabrycznych nie wróci na swój klawisz.",
    backup_lacks_color: "Podświetlenie zostanie pominięte, bo nie wiadomo, jaki miało kolor. Wybierz dowolny kolor w zakładce „Podświetlenie” i porównaj ponownie.",
    backup_hides_color: "Klawiatura nie podaje koloru podświetlenia, więc kolor nie został porównany.",
    backup_has_no_color: "W kopii nie ma koloru podświetlenia, więc kolor nie został porównany.",
    backup_gets_last_color: "W kopii nie ma koloru podświetlenia. Dostanie ono kolor wybrany ostatnio.",
    backup_unknown_effect: "Podświetlenie zostanie pominięte, bo MyGearPanel nie zna jego efektu z kopii.",
    backup_lost_curve: "Krzywa korektora z kopii zastąpi Twoją własną.",
    backup_hub_missing: "Słuchawki nie są połączone przez stację ładującą, więc jej światła \
                         zostaną bez zmian.",
    backup_unknown_value: "Kopia zawiera wartość, której MyGearPanel nie zna, więc ta część zostanie bez zmian.",
    backup_follows_damaged: "Pierwsza kopia jest uszkodzona. Ta powstała później, już po innych zmianach.",
    backup_saved_on,
    backup_kept_macros,
    backup_lost_macros,
    backup_lost_pairs,
    debounce_faster: "Szybciej",
    debounce_safer: "Pewniej",
    sound: "Dźwięk",
    microphone: "Mikrofon",
    controls: "Sterowanie",
    device: "Urządzenie",
    noise_cancellation: "Redukcja hałasu",
    noise_cancellation_level: "Poziom redukcji",
    noise_cancellation_hint: "Przy 0% słychać otoczenie, przy 100% redukcja jest najmocniejsza.",
    hearing_boost: "Wzmocnienie odgłosów gry",
    hearing_boost_hint: "Podgłaśnia ciche dźwięki. W słuchawkach nazywa się to Superhuman Hearing.",
    hearing_boost_footsteps: "Kroki",
    hearing_boost_gunshots: "Strzały",
    hearing_boost_legacy: "Klasyczne",
    hearing_boost_level: "Siła",
    mic_muted: "Wyciszony",
    mic_sensitivity: "Czułość",
    mic_monitoring: "Odsłuch głosu",
    mic_monitoring_short: "Odsłuch",
    mic_monitoring_hint: "Odsłuch głosu to głośność, z jaką słyszysz siebie.",
    mic_monitoring_off: "Wyłączony",
    mic_monitoring_low: "Niski",
    mic_monitoring_medium: "Średni",
    mic_monitoring_high: "Wysoki",
    noise_gate: "Bramka szumów",
    noise_gate_short: "Bramka",
    noise_gate_level: "Próg",
    noise_gate_hint: "Wycina ciche dźwięki, gdy nie mówisz. Za wysoki próg utnie też cichą mowę.",
    wheel: "Pokrętło",
    wheel_game_chat: "Gra / czat",
    wheel_bass: "Basy",
    wheel_treble: "Soprany",
    wheel_help: "„Odsłuch” to głośność, z jaką słyszysz siebie. „Bramka” to bramka szumów: wycina ciche dźwięki, gdy nie mówisz.",
    button: "Przycisk",
    button_help: "„Korektor” wybiera następne ustawienie korektora. „Bramka” włącza i wyłącza bramkę szumów, która wycina ciche dźwięki, gdy nie mówisz.",
    auto_shut_off: "Wyłącz po bezczynności",
    auto_shut_off_never: "Nigdy",
    wake_on_motion: "Włącz po poruszeniu",
    hub_lights: "Światła stacji ładującej",
    hub_light_first: "Światło 1",
    hub_light_second: "Światło 2",
    spare_battery: "Zapasowa bateria",
    in_charging_hub: "W stacji ładującej",
    no_spare_battery: "W stacji ładującej nie ma baterii.",
    volume_limiter: "Ogranicznik głośności",
    mute_led: "Dioda wyciszenia",
    mute_led_off: "Wyłączona",
    mute_led_low: "Niska",
    mute_led_medium: "Średnia",
    mute_led_high: "Wysoka",
    bluetooth: "Bluetooth",
    bluetooth_on_power_up: "Włączaj Bluetooth ze słuchawkami",
    bluetooth_call_audio: "Podczas rozmów przez Bluetooth",
    bluetooth_call_do_nothing: "Bez zmian",
    bluetooth_call_lower_12db: "Ścisz o 12 dB",
    bluetooth_call_mute_game: "Wycisz grę",
    equalizer: "Korektor (dB)",
    equalizer_short: "Korektor",
    preset_signature: "Signature",
    preset_flat: "Płaski",
    preset_bass: "Basy",
    preset_bass_and_treble: "Basy i wysokie tony",
    preset_smiley: "Smiley",
    preset_vocal: "Głosy",
    preset_focus: "Skupienie",
    preset_full: "Pełny",
    preset_clear: "Wyraźny",
    preset_smooth: "Łagodny",
    preset_balanced: "Zrównoważony",
    preset_custom: "Własny",
    preset_not_saved: "Niezapisany",
    save_as_custom: "Zapisz jako Własny",
    save_as_custom_hint: "Zastąpi zapisaną krzywą „Własny”",
    gain,
    frequency,
    setting_auto_shut_off: "wyłączanie po bezczynności",
    setting_wake_on_motion: "włączanie po poruszeniu",
    setting_mic_sensitivity: "czułość mikrofonu",
    setting_mic_monitoring: "odsłuch głosu",
    setting_noise_gate: "bramka szumów",
    setting_hearing_boost: "wzmocnienie odgłosów gry",
    setting_noise_cancellation: "redukcja hałasu",
    setting_wheel: "funkcja pokrętła",
    setting_button: "funkcja przycisku",
    setting_equalizer: "korektor",
    setting_hub_lights: "światła stacji ładującej",
    setting_volume_limiter: "ogranicznik głośności",
    setting_mute_led: "dioda wyciszenia",
    setting_bluetooth_on_power_up: "włączanie Bluetooth ze słuchawkami",
    setting_bluetooth_call_attenuation: "dźwięk podczas rozmów Bluetooth",
    dpi_separate_xy: "Osobno dla osi X i Y",
    lift_off: "Odległość (LOD)",
    lift_off_hint: "Jak wysoko można unieść mysz, zanim przestanie śledzić ruch.",
    lift_off_auto_hint: "W automatycznym trybie powierzchni mysz używa tej odległości tylko \
                         na powierzchni, którą rozpozna.",
    lift_off_low: "Mała",
    lift_off_medium: "Średnia",
    lift_off_high: "Duża",
    surface: "Powierzchnia",
    surface_mode: "Tryb",
    surface_auto: "Automat",
    surface_gaming: "Gry",
    surface_standard: "Zwykły",
    surface_help: "Jak mysz czyta podkładkę.",
    stored_in_mouse: "Zapisane w myszy.",
    main_buttons: "Główne przyciski (LIGHTFORCE)",
    main_buttons_short: "Przyciski główne",
    switches_hybrid: "Hybrydowe",
    switches_optical: "Tylko optyczne",
    switches_optical_short: "Optyczne",
    switches_help: "W trybie „Tylko optyczne” mechaniczna część przełącznika nie jest używana.",
    scroll_guard: "Ignoruj pojedynczy skok kółka (BHOP)",
    scroll_guard_time: "Czas na drugi skok (ms)",
    wheel_bhop: "Kółko (BHOP)",
    scroll_guard_help: "Pierwszy skok liczy się dopiero, gdy w tym czasie przyjdzie drugi.",
    rates_depend: "Dostępne wartości zależą od połączenia.",
    g_hub_running: "Logitech G HUB jest uruchomiony. MyGearPanel nadal działa, ale G HUB może \
                    nadpisać te wartości.",
    steelseries_gg_running: "SteelSeries GG jest uruchomiony. MyGearPanel nadal działa, ale \
                             SteelSeries GG może nadpisywać podświetlenie i ekran OLED.",
    turtle_beach_swarm_running: "Turtle Beach Swarm II jest uruchomiony. Ze słuchawkami może \
                                 rozmawiać tylko jeden program, więc zamknij go, żeby używać \
                                 MyGearPanel.",
    icue_running: "Corsair iCUE jest uruchomiony. Urządzeniem może sterować tylko jeden \
                   program. Zakończ iCUE całkowicie, także przez ikonę przy zegarze: samo \
                   zamknięcie okna nie wystarczy.",
    dismiss: "Zamknij",
    setting_dpi: "czułość",
    setting_dpi_xy: "czułość X/Y",
    setting_polling_rate: "częstotliwość raportowania",
    setting_lift_off: "odległość od powierzchni (LOD)",
    setting_surface: "tryb powierzchni",
    setting_switches: "tryb przełączników LIGHTFORCE",
    setting_scroll_guard: "filtr skoków kółka (BHOP)",
    setting_lighting: "podświetlenie",
    setting_brightness: "jasność",
    setting_sleep: "czas usypiania",
    setting_debounce: "filtr drgań",
    setting_stored_light: "efekt podświetlenia",
    setting_key_colors: "kolory klawiszy",
    setting_snap_tap: "Snap Tap",
    setting_all: "wszystkie ustawienia",
    failure_apply,
    failure_of_device,
    failure_restore,
    failure_read,
    failure_take_control: "Nie udało się przejąć ustawień urządzenia.",
    failure_save: "Nie udało się zapisać ustawień w urządzeniu.",
    failure_change_key: "Nie udało się zmienić działania klawisza.",
    reason_not_connected: "Urządzenie jest uśpione, wyłączone albo poza zasięgiem.",
    reason_timed_out: "Urządzenie nie odpowiedziało na czas.",
    reason_invalid_value: "Urządzenie nie przyjmuje tej wartości; niczego nie wysłano.",
    reason_unsupported: "Urządzenie nie ma tego ustawienia.",
    reason_protocol: "Urządzenie odpowiedziało błędem.",
    reason_transport: "Windows nie może połączyć się z urządzeniem.",
    reason_no_backup: "Nie udało się najpierw zapisać kopii ustawień urządzenia, więc nic nie \
                       zmieniono.",
    reason_changed_meanwhile: "Klawisze zmieniły się w międzyczasie, więc nic nie zapisano. \
                               Spróbuj jeszcze raz.",
    save_no_location: "Nie można zapisać ustawień: Windows nie wskazuje dla nich folderu \
                       (APPDATA). Obowiązują do zamknięcia MyGearPanel.",
    save_failed: "Nie udało się zapisać pliku ustawień. Wartości obowiązują do zamknięcia \
                  MyGearPanel.",
    file_damaged: "Część zapisanych ustawień była uszkodzona i nie jest używana. Kopia: \
                   %APPDATA%\\MyGearPanel",
    file_unreadable: "Nie udało się odczytać pliku ustawień, więc jego ustawienia nie są używane. \
                      Plik zostaje w %APPDATA%\\MyGearPanel, przynajmniej jako kopia.",
    worker_failed: "Nie udało się rozpocząć wyszukiwania urządzeń. Uruchom MyGearPanel ponownie.",

    check_for_updates: "Sprawdź aktualizacje",
    checking_for_updates: "Sprawdzanie aktualizacji...",
    check_again: "Sprawdź ponownie",
    asking_github: "Łączenie z GitHub Releases...",
    update_no_releases: "Nie opublikowano jeszcze żadnej wersji.",
    update_up_to_date: "Masz najnowszą wersję MyGearPanel.",
    update_available,
    update_failed,
    cannot_run,
    runs_as_administrator: "MyGearPanel już działa jako administrator, dlatego nie można stąd pokazać jego okna. Otwórz je ikoną obok zegara.",
    update_and_restart: "Zaktualizuj i uruchom ponownie",
    downloading_update: "Pobieranie...",
    update_try_again: "Spróbuj ponownie",
    update_progress,
    update_install_failed,
    update_installed,
    update_not_installed,

    gallery_title: "Galeria komponentów",
    gallery_subtitle: "Wszystkie wspólne elementy mygearpanel-ui z przykładowymi wartościami",
    gallery_tabs: ["Przegląd", "Wydajność", "Podświetlenie", "Przyciski"],
    connection: "Połączenie",
    firmware_and_connection: "Firmware i połączenie",
    connection_and_settings: "Połączenie i ustawienia",
    receiver: "Odbiornik",
    connection_wireless: "Odbiornik bezprzewodowy",
    connection_bluetooth: "Bluetooth",
    connection_cable: "Kabel",
    sensitivity: "Czułość",
    exact_value: "Dokładna wartość",
    values_kept_by_app: "MyGearPanel ustawia wartości po każdym podłączeniu myszy.",
    unit_dpi: "DPI",
    dpi_stage,
    dpi_hint: "Niższe wartości dają precyzyjniejsze celowanie, wyższe – szybsze obroty.",
    levels_help: "Do pięciu poziomów. Suwak zmienia wybrany.",
    hand_moves: "Ruch ręki o 2,5 cm",
    of_screen: |percent| format!("ok. {percent}% ekranu"),
    reach_help: "Pasek jest przybliżony: ustawienia wskaźnika w Windows i grach zmieniają wynik.",
    add_level: "Dodaj poziom",
    levels_full: "Najwyżej 5 poziomów. Usuń jeden, aby dodać nowy.",
    remove_level: |level| format!("Usuń poziom {level}"),
    polling_rate: "Częstotliwość raportowania",
    unit_hz: "Hz",
    report_interval,
    polling_rate_hint: "Wyższa wartość to szybsza reakcja, ale więcej pracy dla procesora.",
    polling_rate_battery_hint: "Wyższa wartość to szybsza reakcja, ale więcej pracy dla procesora i \
                                krótszy czas pracy na baterii.",
    battery: "Bateria",
    battery_time_left,
    discharging: "Rozładowuje się",
    headset: "Słuchawki",
    charging: "Ładowanie",
    charging_full_in,
    buttons: "Przyciski",
    apply: "Zastosuj",
    reset: "Przywróć",
    disabled: "Nieaktywny",
    show_all_settings: "Pokaż wszystkie ustawienia",
    sensor: "Sensor",
    show_on_taskbar: "Pokazuj baterię na pasku zadań",
    low_battery_level: "Niski poziom baterii",
    low_battery_level_hint: "Przy tym poziomie pojawia się powiadomienie, a bateria na pasku \
                             zadań robi się czerwona.",
    battery_low: "Niski",
    time_left: "Pozostały czas",
    hours_of_use,
    lasts_until,
    lasts_until_tomorrow: "Wystarczy do jutra",
    lasts_over_a_month: "Wystarczy na ponad miesiąc",
    until_weekdays: [
        "poniedziałku",
        "wtorku",
        "środy",
        "czwartku",
        "piątku",
        "soboty",
        "niedzieli",
    ],
    battery_charges: "Ładuje się",
    full_in,
    battery_full: "Naładowana",
    battery_full_hint: "Podłączona do kabla",
    not_enough_data: "Za mało danych",
    not_enough_data_hint: "Pokaże się po kilku godzinach używania",
    measured_of,
    full_battery,
    last_day: "24 godziny",
    last_week: "7 dni",
    last_month: "30 dni",
    not_measured: "brak pomiaru",
    about_level,
    last_charge: "Ostatnie ładowanie lub wymiana",
    charged_to,
    no_charge_yet: "Jeszcze nie było",
    today: "Dzisiaj",
    yesterday: "Wczoraj",
    weekday_names: [
        "Poniedziałek",
        "Wtorek",
        "Środa",
        "Czwartek",
        "Piątek",
        "Sobota",
        "Niedziela",
    ],
    months: [
        "sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru",
    ],
    drain_rate: "Tempo rozładowania",
    percent_per_hour,
    now: "Teraz",
    weekdays: ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."],
    background: "Praca w tle",
    close_to_tray: "Działaj dalej po zamknięciu okna",
    close_to_tray_hint: "MyGearPanel zostaje przy zegarze: jako bateria urządzeń albo jako ikona. \
                         Aby zakończyć, kliknij prawym przyciskiem.",
    start_with_windows: "Uruchamiaj razem z Windows",
    start_blocked: "Windows nie uruchamia MyGearPanel: jest wyłączony w ustawieniach Windows.",
    open_startup_apps: "Otwórz ustawienia Windows",
    tray_open: "Otwórz",
    tray_exit: "Zakończ",
    tray_more,
    low_battery_title: "Niski poziom baterii",
    charge_cycles: "Na ile starczała bateria",
    since,
    days_long,
    hours_in_use,
    usually_lasts,
    charge_notice: "Powiadom o naładowaniu",
    charge_notice_off: "Nie",
    charge_notice_at,
    charged_title: "Możesz już odłączyć kabel",
    charged_line,
    display: "Ekran",
    oled_display: "Ekran OLED",
    oled_live_stats: "Pokazuj zegar, baterię i obciążenie na ekranie",
    oled_refresh_interval: "Odświeżanie",
    oled_metrics: "Wyświetlane wartości (do 4)",
    oled_metric_clock: "Zegar",
    oled_metric_battery: "Bateria",
    oled_metric_cpu_load: "CPU",
    oled_metric_ram: "RAM",
    oled_metric_gpu_temp: "GPU",
    oled_metric_now_playing: "Pokazuj aktualnie odtwarzany utwór",
    oled_stay_light_hint: "Zegar pokazuje godzinę. Ikona myszy, słuchawek lub klawiatury pokazuje stan \
                           baterii tego urządzenia, a kilka urządzeń wyświetla się na zmianę. Ikona \
                           baterii oznacza, że stan baterii nie jest znany. Ikona procesora pokazuje \
                           obciążenie CPU (i temperaturę, jeśli Windows ją udostępnia), kość pamięci \
                           użycie RAM, a karta graficzna obciążenie i temperaturę karty NVIDIA. \
                           Gdy odtwarzacz gra lub jest wstrzymany, zastępuje je bieżący utwór.\nEkran \
                           jest czarny, gdy komputer jest zablokowany lub uśpiony oraz po wyłączeniu tej \
                           opcji.",
    keyboard_in_control: "Klawiatura steruje się sama.",
    take_control: "Przejmij sterowanie",
    controlled_by: "Sterowanie klawiaturą",
    controlled_by_keyboard: "Sama klawiatura",
    controlled_by_app: "MyGearPanel",
    settings_source: "Źródło ustawień",
    keyboard_memory: "Pamięć klawiatury",
    first_control: "MyGearPanel steruje teraz podświetleniem i klawiszami. Profile i makra \
                    klawiatury zostały w jej pamięci.",
    first_control_lights: "MyGearPanel steruje teraz podświetleniem. Własne kolory klawiatury \
                           zostały w jej pamięci.",
    use_keyboard_memory: "Używaj pamięci klawiatury",
    keep_control: "OK",
    controlled_by_hint: "Kolory, klawisze G i pokrętło działają tylko wtedy, gdy klawiaturą steruje \
                         MyGearPanel. Profile i makra zapisane w klawiaturze nie działają, dopóki \
                         nie przełączysz z powrotem. MyGearPanel dostaje wtedy informację o każdym \
                         naciśniętym klawiszu. Nie wysyła jej ani nie zapisuje, poza makrami, które \
                         nagrasz. Profile na tej stronie, najwyżej 5, są zapisane w MyGearPanel, a \
                         nie w klawiaturze. Każdy ma własne kolory, klawisze i pokrętło. Przycisk \
                         profilu włącza następny. Niektóre gry nie pozwalają na programy, które \
                         same naciskają klawisze.",
    controlled_by_lights_hint: "Kolory pojedynczych klawiszy i efekty działają tylko wtedy, gdy \
                                klawiaturą steruje MyGearPanel. Gdy przełączysz z powrotem, wraca \
                                wcześniej wybrane podświetlenie; gdy zamkniesz MyGearPanel, wraca \
                                własne podświetlenie klawiatury. Profile na tej stronie, najwyżej \
                                5, są zapisane w MyGearPanel, a nie w klawiaturze; każdy ma \
                                własne kolory i efekt.",
    profile: "Profil",
    profile_named,
    add_profile: "Dodaj profil",
    copy_of_profile,
    count_of,
    delete_profile,
    delete: "Usuń",
    ask_delete_profile,
    keyboard_profiles_stay: "Profile w pamięci klawiatury zostają bez zmian.",
    keys: "Klawisze",
    wheel_volume: "Głośność",
    wheel_tracks: "Utwory",
    wheel_scroll: "Przewijanie",
    wheel_scroll_sideways: "Przewiń w bok",
    wheel_zoom: "Powiększenie",
    wheel_nothing: "Nic",
    g_keys: "Klawisze G",
    keys_hint: "Kliknij klawisz na rysunku i wybierz, co ma robić; kropka oznacza zmienione klawisze. Zmiany działają tylko wtedy, gdy MyGearPanel jest uruchomiony. G1–G6 działają jak klawisze F13–F18, dopóki ich nie zmienisz: zwykłe klawiatury ich nie mają, więc nadają się na skróty w innych programach. Programy uruchomione jako administrator nie dostają ani klawiszy G, ani zmienionych klawiszy. Makro wciska nagrane klawisze. Są one zapisane jako tekst w pliku ustawień, więc nie nagrywaj haseł. Niektóre gry zabraniają makr. Aby wybrać, co obejmuje blokada skrótów, kliknij kłódkę albo inny klawisz, który blokuje; jeśli żaden tego nie robi, ustaw klawiszowi „Blokada skrótów” w grupie „Klawiatura”.",
    pick_a_key: "Kliknij klawisz, pokrętło albo kłódkę, aby zmienić, co robi.",
    choose_key_hint: "Teraz kliknij na rysunku klawisz, który ma być wciskany.",
    key_cannot_be_chosen: "Tego klawisza nie można wybrać. Kliknij inny.",
    key_is_fixed: "Klawisz Fn działa wewnątrz klawiatury i nie można go zmienić.",
    roller_is_fixed: "Rolka zawsze zmienia głośność.",
    key_as_usual: "działa jak zwykle",
    key_default: "Domyślnie",
    key_or_shortcut: "Klawisz",
    key_media: "Multimedia",
    key_keyboard: "Klawiatura",
    key_mouse: "Mysz",
    mouse_left: "Lewy",
    mouse_right: "Prawy",
    mouse_middle: "Środkowy",
    mouse_back: "Wstecz",
    mouse_forward: "Dalej",
    mouse_wheel_up: "Kółko w górę",
    mouse_wheel_down: "Kółko w dół",
    function_brighter: "Jaśniej",
    function_dimmer: "Ciemniej",
    function_next_effect: "Następny efekt",
    function_next_color: "Kolor efektu",
    function_faster: "Szybciej",
    function_slower: "Wolniej",
    function_speed: "Szybkość efektu",
    function_light_off: "Zgaś światło",
    function_battery: "Pokaż baterię",
    function_connect_again: "Połącz ponownie",
    function_lock_windows: "Blokada Windows",
    function_lock_command: "Blokada dla Maców",
    function_snap_tap: "Snap Tap wł./wył.",
    function_maker_page: "Strona producenta",
    layer_plain: "Bez Fn",
    layer_with_fn: "Z Fn",
    stored_keys_hint: "Kliknij klawisz na rysunku i wybierz, co ma robić. Klawiatura to zapamiętuje, więc działa to też bez MyGearPanel i na innym komputerze. Kropka oznacza klawisze, które robią coś innego niż zwykle.",
    stored_keys_snap_tap_hint: "Klawisze z pary nie mają kropki: znajdziesz je w zakładce „Snap Tap”.",
    stored_keys_fn_hint: "„Z Fn” pokazuje, co robią klawisze, gdy trzymasz Fn.",
    pick_a_stored_key: "Kliknij klawisz, aby zmienić, co robi.",
    keys_cannot_change: "Teraz nie można zmieniać klawiszy.",
    shortcuts_with_fn: "Skróty z Fn",
    all_shortcuts: "Wszystkie skróty",
    pick_a_shortcut: "Kliknij klawisz na rysunku, żeby zmienić skrót.",
    no_shortcuts: "Żaden klawisz nie robi nic innego z Fn.",
    no_shortcut: "bez skrótu",
    cannot_be_changed: "Klawiatura nie pozwala tego zmienić.",
    key_is_in_pair: "Ten klawisz jest w parze. Najpierw ją rozłącz.",
    open_snap_tap: "Otwórz „Snap Tap”",
    open_keys: "Otwórz „Klawisze”",
    work_unknown: "Coś ustawionego w innym programie",
    unknown_work_is_lost: "Jeśli to zmienisz, MyGearPanel nie przywróci obecnego działania.",
    keyboard_reset: "Reset klawiatury",
    keyboard_reset_warning: "Naciśnięcie przywraca ustawienia fabryczne klawiatury.",
    usual_after_reset: "Potem klawisz działa znowu jak zwykle. MyGearPanel nie włączy resetu z powrotem.",
    turn_reset_off: "Wyłącz reset",
    lock_may_stay_on: "Jeśli zmienisz to przy włączonej blokadzie, klawisz Windows nie zadziała, dopóki nie naciśniesz innego klawisza z tą funkcją.",
    command_lock_may_stay_on: "Jeśli zmienisz to przy włączonej blokadzie, klawisz Command nie zadziała, dopóki nie naciśniesz znowu klawisza z tą funkcją.",
    pairs_may_stay_off: "Jeśli zmienisz to przy wyłączonym Snap Tap, nie zadziała, dopóki nie naciśniesz innego klawisza z tą funkcją.",
    stored_keys_not_read: "Klawisze nie są jeszcze odczytane.",
    stored_keys_not_read_open_again: "Klawisze nie są jeszcze odczytane. Jeśli się nie pojawią, otwórz tę zakładkę jeszcze raz.",
    stored_keys_not_read_asleep: "Klawisze nie są jeszcze odczytane. Naciśnij klawisz, żeby obudzić klawiaturę.",
    mouse_work,
    pair_with,
    reset_off_then,
    press_modifiers: "Razem z",
    press_key: "Klawisz",
    wheel_turning: "Obracanie",
    wheel_pressing: "Naciskanie",
    key_macro: "Makro",
    macro_is_empty: "nic jeszcze nie nagrano",
    record: "Nagraj",
    stop_recording: "Zakończ",
    recording_hint: "Nagrywanie: naciskaj klawisze, a potem kliknij myszą „Zakończ”.",
    macro_recording: "Nagranie",
    macro_play: "Odtwórz",
    macro_more_keys,
    seconds,
    macro_playback: "Odtwarzanie",
    macro_once: "Raz",
    macro_while_held: "Gdy trzymasz",
    macro_until_pressed: "Do ponownego wciśnięcia",
    macro_hold: "Wciśnięte na stałe",
    macro_times: "Kilka razy",
    macro_hold_help: "„Wciśnięte na stałe” wciska każdy nagrany klawisz raz i trzyma go, \
                      dopóki nie naciśniesz klawisza makra jeszcze raz. Oś czasu i „Odtwórz” \
                      pokazują nagranie, a nie to, że klawisze zostają wciśnięte.",
    macro_times_help: "„Kilka razy” kończy się samo. Naciśnij klawisz makra jeszcze raz, aby \
                       przerwać wcześniej.",
    macro_games_help: "Niektóre gry online zabraniają kilku czynności po jednym naciśnięciu \
                       klawisza. Zanim użyjesz tam makra, sprawdź zasady gry.",
    macro_pauses: "Przerwy",
    macro_pauses_recorded: "Jak nagrane",
    macro_pauses_fixed: "Stałe",
    macro_pick_hint: "Wybierz pasek, aby go poprawić lub usunąć.",
    macro_remove_hint: "Wybierz pasek, aby go usunąć.",
    macro_held: "Czas trzymania",
    macro_pause_after: "Potem przerwa",
    macro_remove: "Usuń",
    macro_space: "Miejsce",
    save_macro: "Zapisz w klawiaturze",
    macro_not_saved: "Jeszcze niezapisane. Klawisz odtworzy to dopiero po zapisaniu w klawiaturze.",
    macro_is_saved: "Zapisane w klawiaturze",
    macros_saving: "Trwa zapisywanie w klawiaturze. To zajmie kilka sekund.",
    macros_finishing: "Trwa kończenie zmiany. To zajmie kilka sekund.",
    macros_removing: "Trwa usuwanie wszystkich makr. To zajmie kilka sekund.",
    macro_too_long: "To makro się nie zmieści. Usuń z niego kilka klawiszy albo ustaw coś \
                     innego na klawiszu z innym makrem.",
    macros_are_full: "Nie ma miejsca na kolejne makro. Ustaw coś innego na klawiszu, który \
                      ma makro.",
    macro_without_keys: "Nie ma czego zapisać, a klawisz nadal odtwarza stare makro. Nagraj \
                         nowe albo wybierz „Domyślnie”.",
    recording_was_full: "Nagrywanie się skończyło, bo zabrakło miejsca.",
    recording_was_long: "Nagrywanie skończyło się po minucie, bo dłuższe być nie może.",
    recording_lost_window: "Nagrywanie się skończyło, bo to okno przestało być aktywne.",
    recording_was_left: "Nagrywanie się skończyło, bo na stronie pokazano coś innego.",
    macro_not_stored: "Makro nie zostało zapisane.",
    macros_not_changed: "Nie udało się.",
    macro_unknown_key: "Klawiatura nie potrafi wcisnąć jednego z klawiszy.",
    macro_no_copy: "Nie udało się najpierw zapisać kopii na komputerze.",
    key_does_nothing_now: "Klawisz teraz nic nie robi.",
    macro_is_missing: "Brakuje makra",
    missing_macro_plays_all: "W klawiaturze nie ma makra tego klawisza. Naciśnięcie odtworzy \
                              wszystkie zapisane makra.",
    save_macro_again: "Zapisz to makro jeszcze raz albo wybierz „Domyślnie”.",
    record_macro_again: "Wybierz „Domyślnie” albo nagraj nowe makro.",
    foreign_macro: "Makro z innego programu",
    foreign_macros: "Makra z innego programu",
    foreign_macros_text: "W klawiaturze są makra, których MyGearPanel nie zna, zwykle z \
                          innego programu, więc nie może ich pokazać ani zachować. Aby \
                          zapisać własne, najpierw usuń tamte. Znikną na zawsze, bo nie ma \
                          ich w żadnej kopii.",
    remove_all_macros: "Usuń wszystkie makra",
    ask_remove_macros: "Usunąć wszystkie makra z klawiatury? Nie ma ich w żadnej kopii, więc \
                        nie da się ich przywrócić. Klawisze z makrami będą działać jak \
                        zwykle.",
    remove_for_good: "Usuń na zawsze",
    macros_unreadable: "Nie udało się odczytać makr",
    macros_unreadable_text: "Nadal są w klawiaturze. Dopóki nie zostaną odczytane, nie można \
                             zapisać makra.",
    macros_not_read: "Trwa odczytywanie makr z klawiatury.",
    macros_read_when_back: "Makra zostaną odczytane, gdy klawiatura wróci.",
    macros_unfinished: "Zmiana nie została dokończona",
    macros_unfinished_text: "Klawisz może teraz nic nie robić albo pisać coś innego. Wybierz \
                             „Dokończ zmianę”, zanim zmienisz inny klawisz.",
    finish_macros: "Dokończ zmianę",
    removal_unfinished_text: "Nie wszystkie makra zostały usunięte, więc klawisz może teraz \
                              nic nie robić albo pisać coś innego. Wybierz „Dokończ \
                              usuwanie”, zanim zmienisz jakiś klawisz.",
    finish_removal: "Dokończ usuwanie",
    macros_unclear_text: "Od tego czasu coś innego zmieniło klawiaturę, więc MyGearPanel nie \
                          może dokończyć zmiany. Dopóki nie usuniesz wszystkich makr, \
                          klawisz może nic nie robić albo pisać coś innego.",
    keys_wait_for_macros: "Zmiana makra nie została dokończona. Dokończ ją, zanim zmienisz parę.",
    stored_macro_help: "Klawiatura sama odtwarza makro, także gdy MyGearPanel nie działa.",
    macro_draft_help: "To, czego nie zapiszesz, zniknie, gdy zakończysz MyGearPanel.",
    macro_stops_help: "Odtwarzane makro zatrzyma się, gdy otworzysz tu stronę tej klawiatury.",
    macro_keys_help: "Nie da się nagrać klawisza Windows, Alt + Tab ani Ctrl + Alt + Del. \
                      Nie nagrywaj haseł: makro jest zapisane jako tekst w pliku na tym \
                      komputerze i w klawiaturze.",
    macro_bytes,
    macro_restart_help,
    choose_key: "Wybierz na rysunku",
    cancel: "Anuluj",
    volume_up: "Głośniej",
    volume_down: "Ciszej",
    play_pause: "Graj / pauza",
    previous_track: "Poprzedni utwór",
    next_track: "Następny utwór",
    next_profile: "Następny profil",
    shortcut_lock: "Blokada skrótów",
    shortcut_lock_what: "Co blokuje",
    shortcut_lock_hint: "Przycisk z kłódką wyłącza te skróty, żeby przypadkowe naciśnięcie nie wyrzuciło Cię z gry. Gdy są zablokowane, przycisk świeci na czerwono. Naciśnij go jeszcze raz, aby odblokować.",
    windows_key: "Klawisz Windows",
    group_letters: "Litery",
    group_arrows: "Strzałki",
    group_function_keys: "Klawisze F",
    group_digits: "Cyfry",
    group_edge: "Krawędź",
    key_colors_hint: "Klikaj klawisze na rysunku albo przeciągnij po nich ramkę, a potem wybierz \
        kolor. Drugie kliknięcie odznacza klawisz, a ramka zaczęta na zaznaczonym klawiszu odznacza kilka naraz. Działają też strzałki, spacja i Esc. Gdy nic nie jest zaznaczone, kolor dotyczy całej \
        klawiatury, ale klawisze z własnym kolorem zachowują go, dopóki go nie wyczyścisz. \
        Po ponownym uruchomieniu programu kolor większości klawiszy uchodzi za kolor całej klawiatury. \
        Grupa zaznacza tylko swoje klawisze, a kilka grup zaznaczysz ramką albo klikając klawisze. \
        Pod „Kolory” rysunek zawsze pokazuje Twoje kolory, a efekt zobaczysz pod „Efekt”.",
    whole_keyboard: "Cała klawiatura",
    parts_selected,
    several_colors: "Różne kolory",
    effect: "Efekt",
    effect_static: "Stałe",
    effect_breathing: "Oddychanie",
    effect_color_cycle: "Zmiana kolorów",
    effect_wave: "Fala",
    effect_key_glow: "Poświata klawiszy",
    effect_ripple: "Kręgi",
    effect_rain: "Deszcz",
    effect_sweep: "Przelot",
    effect_spiral: "Spirala",
    effect_twinkle: "Migotanie",
    effect_fire: "Ogień",
    effect_aurora: "Zorza",
    effect_gradient: "Gradient",
    effect_heat_map: "Mapa ciepła",
    effect_sparks: "Iskry",
    effect_music: "Muzyka",
    effect_static_hint: "Klawisze świecą bez zmian kolorami, które wybierasz pod „Kolory”.",
    effect_breathing_hint: "Twoje kolory na przemian ciemnieją i jaśnieją, ale nigdy nie gasną. Efekt działa sam.",
    effect_color_cycle_hint: "Wszystkie klawisze mają ten sam kolor, który powoli przechodzi przez całą tęczę. Efekt działa sam i zasłania Twoje kolory.",
    effect_wave_hint: "Kolory płyną po klawiaturze w wybranym kierunku: cała tęcza albo dwa, które wybierzesz. Efekt działa sam i zasłania Twoje kolory.",
    effect_key_glow_hint: "Naciśnięty klawisz rozświetla się kolorem efektu i wraca do Twojego. Szybkość decyduje, jak długo gaśnie.",
    effect_ripple_hint: "Od naciśniętego klawisza rozchodzi się krąg w kolorze efektu i po chwili znika.",
    effect_rain_hint: "Krople w dwóch kolorach spadają z góry na dół nad Twoimi kolorami. Efekt działa sam.",
    effect_sweep_hint: "Linia w kolorze efektu przesuwa się nad Twoimi kolorami od lewej do prawej i z powrotem. Efekt działa sam.",
    effect_spiral_hint: "Kolory kręcą się wokół środka klawiatury: cała tęcza albo dwa, które wybierzesz. Efekt działa sam i zasłania Twoje kolory.",
    effect_twinkle_hint: "Pojedyncze klawisze łagodnie przechodzą w jeden z dwóch kolorów i wracają do Twojego koloru. Efekt działa sam.",
    effect_fire_hint: "Płomienie unoszą się od dołu klawiatury. Pierwszy kolor to płomień, drugi – jego najgorętsze miejsca. Efekt działa sam i zasłania Twoje kolory.",
    effect_aurora_hint: "Szerokie pasma światła powoli suną po klawiaturze jak zorza po niebie: w dwóch kolorach, które wybierzesz, albo w całej tęczy. Efekt działa sam i zasłania Twoje kolory.",
    effect_gradient_hint: "Jeden kolor płynnie przechodzi w drugi w wybranym kierunku. Efekt stoi w miejscu i zasłania Twoje kolory.",
    effect_heat_map_hint: "Im częściej naciskasz klawisz, tym bliżej mu do koloru „Często używane”. Nieużywany stygnie i najpóźniej po około minucie znów ma Twój kolor.",
    effect_sparks_hint: "Z naciśniętego klawisza lecą iskry: przy klawiszu w pierwszym kolorze, dalej w drugim.",
    effect_music_hint: "Podąża za dźwiękiem z komputera (stąd nutka): słupki na klawiszach pokazują niskie tony po lewej, wysokie po prawej.\nMikrofon nie jest używany, a dźwięk nie jest zapisywany ani nigdzie wysyłany.\nBez dźwięku klawisze świecą przyciemnionymi Twoimi kolorami, a rysunek pokazuje przykład, aż coś zagra.",
    follows_keys_hint: "Reaguje na klawisze, które naciskasz (stąd znaczek klawiatury).",
    typed_keys_hint: "Nic z tego, co piszesz, nie jest zapisywane. Rysunek pokazuje przykład, aż naciśniesz klawisz w tym oknie. Tego, co piszesz w innych oknach, nigdy nie pokazuje: po takim pisaniu czeka, aż efekt zniknie z klawiszy.",
    effects_hint: "Znaczek na kafelku mówi, co porusza efekt: mała klawiatura to klawisze, które naciskasz, a nutka – dźwięk z komputera. Efekt z literą „i” działa sam albo stoi w miejscu.\nNajedź na znaczek albo go kliknij, aby przeczytać opis efektu. Bez myszy: na kafelku naciśnij strzałkę w prawo, a potem spację.",
    effects_lights_hint: "Znaczek na kafelku mówi, co porusza efekt: nutka to dźwięk z komputera, a litera „i” oznacza, że efekt działa sam albo stoi w miejscu.\nNajedź na znaczek albo go kliknij, aby przeczytać opis efektu. Bez myszy: na kafelku naciśnij strzałkę w prawo, a potem spację.",
    effects_all: "Wszystkie",
    effects_own: "Świecą same",
    effects_keys: "Klawisze",
    effects_sound: "Dźwięk",
    effects_search: "Szukaj efektu",
    effects_show_all: |count| format!("Pokaż wszystkie ({count})"),
    effects_show_fewer: "Pokaż mniej",
    effects_none: "Nie ma takiego efektu.",
    effect_stars: "Gwiazdy",
    effect_snow: "Śnieg",
    effect_tilt: "Ukośne pasy",
    effect_fountain: "Fontanna",
    effect_curtain: "Kurtyna",
    effect_rotating: "Wirowanie",
    effect_pulsating: "Pulsowanie",
    effect_flowing: "Wąż",
    effect_shuttle: "Tam i z powrotem",
    effect_colorful: "Wielobarwne",
    effect_key_light: "Zapalanie",
    effect_key_dark: "Gaszenie",
    effect_along_row: "Wzdłuż rzędu",
    effect_two_bars: "Dwa słupy",
    stored_static_hint: "Klawisze świecą równo. Nic się nie porusza.",
    stored_wave_hint: "Kolumny kolorów płyną przez klawiaturę w wybraną stronę. Przy jednym kolorze po świecących klawiszach przesuwa się ciemniejsza kolumna.",
    stored_breathing_hint: "Cała klawiatura powoli gaśnie i znów się rozjaśnia. W tęczy każdy oddech ma kolejny kolor.",
    stored_color_cycle_hint: "Wszystkie klawisze mają ten sam kolor, który powoli przechodzi przez całą tęczę.",
    stored_stars_hint: "Pojedyncze klawisze lekko przygasają i wracają, bardzo spokojnie. W tęczy pojedyncze klawisze nabierają mocnego koloru wśród bladych.",
    stored_snow_hint: "Płatki światła spadają z górnego rzędu na dolny, a ślad za nimi gaśnie.",
    stored_tilt_hint: "Ukośne pasy światła przesuwają się przez klawiaturę w wybraną stronę.",
    stored_fountain_hint: "Od klawiszy 9 i O rozchodzą się kręgi aż do krawędzi: w kolorach tęczy albo jako ciemniejszy krąg na świecących klawiszach.",
    stored_curtain_hint: "Rzędy kolorów przesuwają się w dół albo w górę. Przy jednym kolorze po świecących klawiszach przesuwa się ciemniejszy rząd.",
    stored_rotating_hint: "Kolory kręcą się wokół środka klawiatury jak koło, w wybranym kierunku. Przy jednym kolorze po świecących klawiszach krąży ciemniejsza część.",
    stored_pulsating_hint: "Ciemniejsze plamy biegną od środka na boki, na przemian w górnych i dolnych rzędach.",
    stored_flowing_hint: "Jedno światło biegnie po ciemnej klawiaturze, rząd po rzędzie, w wybranym kierunku.",
    stored_shuttle_hint: "Dwa słupy światła ruszają od lewej i prawej krawędzi, mijają się na środku i wracają. W tęczy świecą wszystkie klawisze, a kolory zbiegają się i rozchodzą.",
    stored_colorful_hint: "Każdy klawisz ma własny kolor i przechodzi przez wszystkie.",
    stored_key_light_hint: "Klawiatura jest ciemna. Naciśnięty klawisz zapala się i powoli gaśnie.",
    stored_key_dark_hint: "Świecą wszystkie klawisze. Naciśnięty gaśnie i powoli wraca.",
    stored_rings_hint: "Klawiatura jest ciemna. Od naciśniętego klawisza rozchodzi się krąg światła.",
    stored_along_row_hint: "Klawiatura jest ciemna. Od naciśniętego klawisza światło biegnie wzdłuż jego rzędu w obie strony.",
    stored_two_bars_hint: "Klawiatura jest ciemna. Od naciśniętego klawisza dwa słupy na całą wysokość biegną w lewo i w prawo.",
    stored_runs_hint: "Działa w klawiaturze, także bez MyGearPanel.",
    stored_example_hint: "Rysunek pokazuje przykład, a nie to, co piszesz.",
    stored_effects_hint: "Te efekty działają w samej klawiaturze, także bez MyGearPanel, a przy każdej zmianie klawiatura raz mrugnie. Przy jasności 0% podświetlenie jest wyłączone.\nKolor wybrany skrótem z Fn pojawi się tutaj w ciągu kilku sekund albo po ponownym otwarciu tej strony. Koloru ustawionego innym programem albo na innym komputerze klawiatura nie podaje, więc zobaczysz tu stary, dopóki nie wybierzesz koloru.\nMała klawiatura na kafelku oznacza, że efekt reaguje na klawisze, które naciskasz. Najedź na znaczek albo go kliknij, aby przeczytać opis efektu. Bez myszy: na kafelku naciśnij strzałkę w prawo, a potem spację.",
    stored_color_unknown: "Klawiatura nie podaje swojego koloru. Wybierz kolor, a pozostałe opcje znów zadziałają.",
    stored_key_colors: "Klawiatura świeci teraz kolorami klawiszy. Efekt je zastąpi, ale zostaną w pamięci klawiatury: włączysz je ponownie pod „Kolory”.",
    stored_shows_effect,
    stored_shows_nothing: "Klawiatura ma teraz wyłączone podświetlenie.",
    stored_shows_unknown: "Klawiatura świeci teraz w sposób, którego MyGearPanel nie zna.",
    stored_colors_wait: "Te kolory pokaże, gdy je włączysz albo wybierzesz nowy kolor.",
    stored_no_colors: "Żaden klawisz nie ma jeszcze koloru. Wybierz kolor, a klawiatura go pokaże.",
    stored_color_lost: "Kolor efektu wtedy przepadnie, bo klawiatura go nie podaje.",
    turn_on: "Włącz kolory",
    stored_light_unknown: "Klawiatura świeci w sposób, którego MyGearPanel nie zna. Aby to zmienić, wybierz efekt albo kolor.",
    stored_one_color: "Jeden kolor",
    take_color: "Z klawisza",
    take_color_hint: "Kliknij klawisz",
    clear_own_keys: "Wyczyść własne klawisze",
    changes_all_keys: "Zmieni wszystkie klawisze",
    blend_add: "Dodaj kolor",
    blend_remove: "Usuń kolor",
    blend_across: "W poziomie",
    blend_down: "W pionie",
    blend_diagonal: "Po skosie",
    blend_from_middle: "Od środka",
    theme_sunset: "Zachód słońca",
    theme_ocean: "Ocean",
    theme_forest: "Las",
    theme_lava: "Lawa",
    theme_neon: "Neon",
    theme_own: "Własne",
    direction_counterclockwise: "Przeciwnie do zegara",
    direction_clockwise: "Zgodnie z zegarem",
    effect_speed: "Szybkość",
    speed_slow: "Wolno",
    speed_normal: "Średnio",
    speed_fast: "Szybko",
    effect_direction: "Kierunek",
    direction_right: "W prawo",
    direction_left: "W lewo",
    direction_up: "W górę",
    direction_down: "W dół",
    effect_colors: "Kolory",
    wave_rainbow: "Tęcza",
    wave_two_colors: "Dwa kolory",
    color_to_change: "Zmieniany kolor",
    effect_color: "Pierwszy kolor",
    effect_second_color: "Drugi kolor",
    color_of_rare_keys: "Rzadko używane",
    color_of_frequent_keys: "Często używane",
    color_of_bar_bottom: "Dół słupków",
    color_of_bar_top: "Góra słupków",
    edge_lights: "Krawędź, logo, pokrętło",
    edge_own_colors: "Własne kolory",
    edge_like_keys: "Jak klawisze",
    indicators: "Wskaźniki",
    indicators_hint: "Wskaźnik to klawisz, który pokazuje stan, ponad Twoimi kolorami i efektami. Klawisz Caps Lock świeci na biało, gdy włączone są wielkie litery; wśród białych klawiszy nie będzie się wyróżniać. Kłódka świeci na czerwono, gdy skróty są zablokowane. Jeśli Caps Lock przełączy coś innego, na przykład inna klawiatura lub program, ta klawiatura zauważy to, gdy następnym razem naciśniesz na niej Caps Lock.",
    part_profile: "Profil",
    part_wheel_ring: "Obwódka",
    part_lock: "Blokada",
    part_logo: "Logo",
    part_calculator: "Kalkulator",
    part_mute: "Wycisz dźwięk",
    part_stop: "Stop",
    part_previous: "Wstecz",
    part_play: "Graj",
    part_next: "Dalej",
    part_volume_roller: "Rolka głośności",
    deselect: "Odznacz",
    deselect_count,
    undo: "Cofnij",
    back_to: |setting, value| format!("Wróć do: {setting}, {value}"),
    switch_on: "włączone",
    switch_off: "wyłączone",
    lighting: "Podświetlenie",
    lighting_onboard: "Wbudowane",
    lighting_static: "Stały kolor",
    lighting_presets: "Gotowe kolory",
    lighting_last_colors: "Ostatnie",
    lighting_brightness: "Jasność",
    color_off: "Zgaszone",
    lighting_hint: "Tryb wbudowany nie zmienia profilu podświetlenia klawiatury. Jasność skaluje \
                    stały kolor.",
    help_for,
    profile_options: "Opcje profilu",
    drawing_of,
    level_of,
    color: "Kolor",
    color_brightness: "Jasność koloru",
    color_names: [
        "czerwony",
        "pomarańczowy",
        "żółty",
        "zielony",
        "błękitny",
        "niebieski",
        "fioletowy",
        "biały",
    ],
    clear_text: "Wyczyść tekst",
    connected: "Połączono",
    recording_ended: "Nagrywanie zakończone",
    spoken_months: [
        "stycznia",
        "lutego",
        "marca",
        "kwietnia",
        "maja",
        "czerwca",
        "lipca",
        "sierpnia",
        "września",
        "października",
        "listopada",
        "grudnia",
    ],
    gradient_colors: "Kolory przejścia",
    gradient_handle,
    edge_light,
    chart_told,
    macro_line: "Oś czasu makra",
    macro_told,
    punctuation_names: [
        "Grawis",
        "Minus",
        "Równa się",
        "Lewy nawias kwadratowy",
        "Prawy nawias kwadratowy",
        "Ukośnik wsteczny",
        "Średnik",
        "Apostrof",
        "Przecinek",
        "Kropka",
        "Ukośnik",
        "Gwiazdka",
        "Plus",
    ],
    in_words,
    levels_told,
    period_to: "do",
    macro_picked,
};

fn profile_named(name: &str) -> String {
    format!("Profil {name}")
}

fn copy_of_profile(name: &str) -> String {
    format!("Kopia profilu {name}")
}

fn count_of(count: usize, most: usize) -> String {
    format!("{count} z {most}")
}

fn delete_profile(name: &str) -> String {
    format!("Usuń profil {name}")
}

fn ask_delete_profile(name: &str) -> String {
    format!("Usunąć profil {name}? Jego kolory, klawisze i makra znikną na zawsze.")
}

fn stored_shows_effect(effect: &str) -> String {
    format!("Klawiatura świeci teraz efektem „{effect}”.")
}

fn backup_saved_on(day: &str) -> String {
    format!("Zapisana {day}")
}

fn backup_kept_macros(count: usize) -> String {
    format!("Klawisze, które mają teraz makro i je zachowają: {count}.")
}

fn backup_lost_pairs(count: usize) -> String {
    format!("Klawisze, których para nie wróci, bo drugi klawisz ma teraz makro: {count}.")
}

fn backup_lost_macros(count: usize) -> String {
    format!(
        "Klawisze, które miały makro (kopia go nie zawiera) i będą działać jak zwykle: {count}."
    )
}

fn parts_selected(count: usize) -> String {
    format!("Zaznaczone: {count} ✕")
}

fn tray_more(count: usize) -> String {
    format!("+{count} więcej")
}

fn battery_not_connected(name: &str, percent: u8) -> String {
    format!("{name}: brak połączenia, ostatnio {percent}%")
}

fn gain(tenths: i32) -> String {
    crate::gain(tenths, ',')
}

fn frequency(hertz: u16) -> String {
    crate::frequency(hertz, ',')
}

fn low_battery_badge(percent: u8) -> String {
    format!("Niski poziom, {percent}%")
}

fn low_battery_told(percent: u8) -> String {
    format!("Bateria: niski poziom, {percent}%")
}

fn deselect_count(count: usize) -> String {
    format!("Odznacz, zaznaczone: {count}")
}

fn battery_last(percent: u8) -> String {
    format!("ostatnio {percent}%")
}

fn battery_level(percent: u8, charging: bool) -> String {
    if charging {
        format!("{percent}%, ładuje się")
    } else {
        format!("{percent}%")
    }
}

// The setting is named in the nominative, so it is quoted after "ustawienia".
fn failure_apply(setting: &str) -> String {
    format!("Nie udało się zmienić ustawienia „{setting}”.")
}

fn failure_of_device(name: &str, text: &str) -> String {
    format!("{name}: {text}")
}

fn failure_restore(setting: &str) -> String {
    format!("Nie udało się przywrócić zapisanego ustawienia „{setting}”.")
}

fn failure_read(setting: &str) -> String {
    format!("Nie udało się odczytać ustawienia „{setting}”.")
}

fn update_available(version: &str) -> String {
    format!("Dostępna jest nowa wersja: MyGearPanel {version}.")
}

fn cannot_run(reason: &str) -> String {
    format!("MyGearPanel nie może działać:\n{reason}")
}

fn update_failed(reason: &str) -> String {
    format!("Nie udało się sprawdzić aktualizacji: {reason}")
}

fn update_progress(version: &str, percent: u8) -> String {
    format!("Pobieranie MyGearPanel {version}: {percent}%")
}

fn update_install_failed(reason: &str) -> String {
    format!("Nie udało się zaktualizować: {reason}")
}

fn update_installed(version: &str) -> String {
    format!("Zaktualizowano MyGearPanel do wersji {version}.")
}

fn update_not_installed(version: &str) -> String {
    format!("Nie udało się zainstalować MyGearPanel {version}. Obecna wersja działa dalej.")
}

fn dpi_stage(stage: usize, count: usize) -> String {
    format!("Poziom {stage} z {count}")
}

fn report_interval(ms: f64) -> String {
    // Polish writes a decimal comma: 0,5 ms.
    let ms = ms.to_string().replace('.', ",");
    format!("Raport co {ms} ms")
}

fn hours_of_use(hours: u32) -> String {
    match hours {
        0 => "Mniej niż 1 h używania".to_owned(),
        _ => format!("Ok. {hours} h używania"),
    }
}

fn lasts_until(day: &str) -> String {
    format!("Wystarczy do {day}")
}

fn about_level(level: f32) -> String {
    format!("ok. {level:.0}%")
}

fn measured_of(points: u32, needed: u32) -> String {
    format!("Zmierzono {points} z {needed}% zużycia")
}

fn full_battery(hours: u32) -> String {
    format!("Pełna bateria: ok. {hours} h")
}

fn full_in(hours: u32) -> String {
    format!("Pełna za ok. {}", self::hours(hours))
}

fn charged_to(day: &str, percent: u8) -> String {
    format!("{day}, do {percent}%")
}

fn since(day: &str) -> String {
    format!("Od {day}")
}

fn days_long(days: u32) -> String {
    match days {
        0 => "Poniżej 1 dnia".to_owned(),
        1 => "1 dzień".to_owned(),
        _ => format!("{days} dni"),
    }
}

fn hours_in_use(hours: u32, is_complete: bool) -> String {
    match (hours, is_complete) {
        (0, _) => "poniżej 1 h używania".to_owned(),
        (_, true) => format!("{hours} h używania"),
        (_, false) => format!("min. {hours} h używania"),
    }
}

fn usually_lasts(days: u32) -> String {
    format!("Pełna bateria starcza zwykle na {}", days_long(days))
}

fn charge_notice_at(percent: u8) -> String {
    format!("Przy {percent}%")
}

fn charged_line(name: &str) -> String {
    format!("{name}: naładowano")
}

fn tested_keys(tested: usize, all: usize) -> String {
    format!("Sprawdzone: {tested} z {all}")
}

fn double_presses(keys: &str) -> String {
    format!("Podwójne naciśnięcia: {keys}")
}

fn no_press_seen(keys: &str) -> String {
    format!("Bez reakcji: {keys}")
}

fn more_keys(count: usize) -> String {
    format!("i {count} więcej")
}

fn keys_cannot_be_tested(keys: &str) -> String {
    format!("Nie da się sprawdzić: {keys}.")
}

fn keys_not_at_default(keys: &str) -> String {
    format!("Nie sprawdzono: {keys}. Ustaw „Domyślnie”, aby sprawdzić.")
}

fn keys_need_control(keys: &str) -> String {
    format!("Tylko gdy MyGearPanel steruje klawiaturą: {keys}.")
}

fn keys_by_signal(keys: &str) -> String {
    format!("Tylko sygnał, bez podwójnych naciśnięć: {keys}.")
}

fn turn_seen(name: &str, ways: &str) -> String {
    format!("{name}, jest: {ways}.")
}

fn turn_missing(ways: &str) -> String {
    format!("Brakuje: {ways}.")
}

fn turn_misses(ways: &str) -> String {
    format!("brakuje: {ways}")
}

fn turn_jumps(name: &str, one: &str, other: &str) -> String {
    format!("{name} skacze: {one} i {other}")
}

fn more_keys_without_dot(count: usize) -> String {
    format!("i {count} więcej, na rysunku bez kropki")
}

fn macro_more_keys(count: usize) -> String {
    format!("i jeszcze {count}")
}

fn macro_bytes(used: usize, room: usize) -> String {
    format!("{used} z {room} bajtów")
}

fn macro_restart_help(millis: u32) -> String {
    format!(
        "Gdy makro powtarza się samo, zaczyna od nowa po około {millis} ms, niezależnie od przerw."
    )
}

fn seconds(millis: u32) -> String {
    format!("{} s", crate::seconds(millis, ','))
}

fn percent_per_hour(tenths: u32) -> String {
    format!("{}% na godz.", crate::decimal(tenths, ','))
}

fn mouse_work(name: &str) -> String {
    format!("Mysz: {name}")
}

fn pair_with(key: &str) -> String {
    format!("Para z klawiszem: {key}")
}

fn reset_off_then(key: &str) -> String {
    format!("Potem Fn+{key} działa jak {key}. MyGearPanel nie włączy resetu z powrotem.")
}

fn key_pair(first: &str, second: &str) -> String {
    format!("{first} i {second}")
}

fn pair_hold(first: &str, second: &str) -> String {
    format!("Przytrzymaj {first} lub {second}")
}

fn pair_hold_neither(first: &str, second: &str) -> String {
    format!("Przytrzymaj {first} lub {second}. Razem nie dają nic.")
}

fn pair_gets(key: &str) -> String {
    format!("Gra dostaje {key}")
}

fn pair_gets_both(first: &str, second: &str) -> String {
    format!("Gra dostaje {first} i {second}")
}

fn press_to_switch_on(shortcut: &str) -> String {
    format!("Naciśnij {shortcut}, żeby włączyć.")
}

fn press_to_switch_off(shortcut: &str) -> String {
    format!("Naciśnij {shortcut}, żeby wyłączyć.")
}

fn help_for(title: &str) -> String {
    format!("Pomoc: {title}")
}

fn gradient_handle(number: usize, count: usize, color: &str) -> String {
    format!("Kolor {number} z {count}, {color}")
}

fn edge_light(number: usize) -> String {
    format!("Światło na krawędzi {number}")
}

fn chart_told(now: Option<u8>, lowest: u8, from: &str, to: &str) -> String {
    let now = now.map_or_else(String::new, |now| format!("teraz {now}%, "));
    format!("{now}najniżej {lowest}%, od {from} do {to}")
}

fn macro_told(keys: &[&str], more: usize, millis: u32) -> String {
    let mut told = format!("klawisze: {}", keys.join(", "));
    if more > 0 {
        told = format!("{told} i jeszcze {more}");
    }
    // The form goes with the number as it is shown, which is rounded.
    let shown = crate::seconds(millis, ',');
    let time = shown.strip_suffix(",00").unwrap_or(&shown);
    // A fraction takes "sekundy"; a whole number by its end, but for one.
    let unit = match time.parse::<u32>() {
        Err(_) => "sekundy",
        Ok(1) => "sekunda",
        Ok(n) if (2..=4).contains(&(n % 10)) && !(12..=14).contains(&(n % 100)) => "sekundy",
        Ok(_) => "sekund",
    };
    format!("{told}; {time} {unit}")
}

fn in_words(shown: &str) -> String {
    let words = shown.replace("Ok. ", "Około ").replace("ok. ", "około ");
    words.replace("min. ", "co najmniej ")
}

fn levels_told(from: u8, to: u8) -> String {
    format!("od {from}% do {to}%")
}

fn macro_picked(number: usize, count: usize, key: &str) -> String {
    format!("naciśnięcie {number} z {count}, {key}")
}

fn drawing_of(name: &str) -> String {
    format!("Rysunek: {name}")
}

fn level_of(level: usize, count: usize) -> String {
    format!("Poziom {level} z {count}")
}

fn press_shortcut(shortcut: &str) -> String {
    format!("Naciśnij {shortcut}.")
}

fn press_to_know(shortcut: &str) -> String {
    format!("Naciśnij {shortcut}, a zobaczysz tu, czy jest włączony.")
}

fn pair_always(key: &str) -> String {
    format!("Zawsze {key}")
}

fn key_does_something_else(key: &str) -> String {
    format!("Klawisz {key} robi coś innego, więc nie może być w parze.")
}

fn key_cannot_be_paired(key: &str) -> String {
    format!("Klawisz {key} nie może być w parze.")
}

fn no_room_for_pairs(most: u8) -> String {
    format!("Klawiatura mieści najwyżej {most} par. Rozłącz jedną, żeby dodać nową.")
}

fn left_key(key: &str) -> String {
    format!("Lewy {key}")
}

fn right_key(key: &str) -> String {
    format!("Prawy {key}")
}

fn battery_time_left(hours: u32) -> String {
    format!("Wystarczy jeszcze na ok. {}", self::hours(hours))
}

fn charging_full_in(hours: u32) -> String {
    format!("Ładuje się, pełna za ok. {}", self::hours(hours))
}

/// Returns `count` followed by "godzinę", "godziny" or "godzin".
///
/// These are the accusative forms that follow "na" and "za" ("na 1
/// godzinę", "za 2 godziny", "za 5 godzin").
fn hours(count: u32) -> String {
    let unit = match Language::Polish.plural(count.into()) {
        PluralCategory::One => "godzinę",
        PluralCategory::Few => "godziny",
        PluralCategory::Many | PluralCategory::Other => "godzin",
    };
    format!("{count} {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_picks_one_few_and_many_forms() {
        assert_eq!(hours(1), "1 godzinę");
        assert_eq!(hours(3), "3 godziny");
        assert_eq!(hours(5), "5 godzin");
        assert_eq!(hours(12), "12 godzin");
        assert_eq!(hours(22), "22 godziny");
    }

    #[test]
    fn report_interval_uses_decimal_comma() {
        let text = report_interval(0.5);

        assert_eq!(text, "Raport co 0,5 ms");
    }
}
