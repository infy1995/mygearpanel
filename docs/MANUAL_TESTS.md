# Manual tests

> For: whoever changes the taskbar widgets, the tray icon, closing to the background, the log folder button, installing updates or the OLED live stats. Contains: the checks that need a real desktop and a human, and what was already verified.

Run these on Windows 11 with a device that has a battery connected. Each check
says what you should see.

## Checks a script can do

`scripts/ui-check.ps1` does part of the checks below by itself, with simulated
mice, so no device is needed. It is optional and CI does not run it.

It moves the mouse, clicks and presses keys: run it in a virtual machine or
Windows Sandbox, or do not touch the computer until it ends. Close MyGearPanel
first. The taskbar must not hide itself and no program may be full screen.

```powershell
.\scripts\ui-check.ps1 -List                 # names the cases, starts nothing
.\scripts\ui-check.ps1                       # builds a release, runs every case
.\scripts\ui-check.ps1 -Case exit-no-icon    # runs one case
.\scripts\ui-check.ps1 -AllowDesktopChanges  # also restarts Explorer
```

Screenshots and the messages of the app go to `target/ui-check`. Two of the
screenshots need a person to judge them; the script says what to look for.
A case that the desktop does not allow ends as SKIP with the reason.

A check that a case covers names it as "Script". What the case leaves out is
still to be done by hand.

## Checks

1. **Scaling.** Set the display scaling to 100 %, 125 % and 150 % (sign out
   and in when Windows asks). The widget stays 72 × 32 dip, centred
   vertically on the taskbar, with its right edge left of the notification
   area and clear of other programs' items there. Script: `widget-visible`, at
   the current scaling only; it does not check the size.
2. **Explorer restart.** In PowerShell run `Stop-Process -Name explorer`
   (Windows restarts it). The widgets and the tray icon come back.
   Script: `explorer-restart`, the widget only.
3. **Auto-hide taskbar.** Turn on "Automatically hide the taskbar". The
   widgets slide in and out together with the taskbar, as if they were part of
   it. The tray icon does not flicker (appear and disappear) meanwhile.
4. **Full-screen app.** Play a video full screen. No widget on top of it; the
   widgets return when you leave full screen, and the tray icon stays as it
   was.
5. **More widgets than fit.** Connect more devices than the free space
   holds (or narrow the space with other programs' items). The widgets that
   fit show in sidebar order; the tray icon appears and its tooltip lists the
   rest. When the rest has no room in the tooltip, its last line counts the
   devices left out ("+2 more"). Script: `more-than-fit`, without the order
   and the tooltip.
6. **Exit while hidden.** Close the window (it keeps running), then choose
   Exit from the tray menu. The process ends and no ghost tray icon stays
   (hover the area to check). Script: `close-keeps-running` closes the window,
   `exit-no-icon` chooses Exit after a hidden start.
7. **Second launch while hidden.** Close the window, then start MyGearPanel
   again. The hidden window comes to the front; no second process stays.
   Script: `second-launch`, after a hidden start.
8. **Low battery.** With the tray icon hidden (not pinned), let a device drop
   to the "Low battery level" of its Battery tab (at first 20 %) or less, or reconnect one that is low. One notification appears,
   and not again on every reconnect while the level stays low.
   Script: `low-battery`, one drop to 15 %; judge its screenshot.
9. **Mixed DPI.** With two monitors at different scaling, the tray icon's size
   follows the taskbar it is on.
10. **Widget click.** Click a real widget: the MyGearPanel window comes to the
    front, on that device's page. Click again: the window hides. Another click
    shows it again. Script: `widget-click`, without the page.
11. **Tooltip with the widget off.** Turn off "Show battery on the taskbar" on
    the Battery tab of a device. The tray icon shows and its tooltip text lists that device's
    level.
12. **Widget tooltip.** Rest the mouse on a widget. A tooltip shows the
    device's name and level (e.g. "Mouse 87%") and follows the level when it
    changes.
13. **Notification click.** Click the low-battery notification (check 8). The
    MyGearPanel window comes to the front.
14. **Start with Windows.** Install a release build, then sign out and in. No
    window opens; the widgets (or the tray icon) appear and the mouse has its
    saved settings. Task Manager, Startup apps, lists MyGearPanel. Turn off "Start
    with Windows" in Settings: the entry disappears; turn it on: it returns.
    After an update the entry still works. Uninstalling removes it. A build
    started with `cargo run` never adds an entry, and neither does the portable
    copy, whose Settings page has no such switch.
    Switch MyGearPanel off in Task Manager, Startup apps, and open Settings: below the
    switch, which stays on, a warning says that Windows does not start it. Its button
    opens the Windows settings; switch MyGearPanel on there and go back: the warning is
    gone.
15. **Device not connected.** Switch the mouse off. Its widget stays in its
    place, turns muted without a fill and keeps its last level. Its tooltip
    says "Mouse: not connected, last 87%". Switch the mouse on: the widget is
    as before. Script: `device-lost`, without the tooltip; judge its screenshot.
16. **Log folder.** In Settings click "Open log folder". File Explorer opens
    `%APPDATA%\MyGearPanel\logs` with `mygearpanel.log` in it; if the folder was
    deleted before, it is created first. With `--sample-devices` the button
    does nothing. Without a device, "Supported devices" on the main page opens the
    list of them in the browser.
17. **Install an update.** Install a version older than the newest release and
    change a device setting and a preference. In Settings click "Check for
    updates", then "Update and restart". The percent and the bar grow and the
    window still reacts. MyGearPanel closes and starts again on the Settings page
    with "MyGearPanel was updated to ..."; the setting and the preference are
    kept.
18. **Failed download.** As in check 17, but disconnect the network before you
    click "Update and restart". The page says "Could not update: ..." with a
    "Try again" button, and the app keeps working. Exit and start MyGearPanel: it
    is still the old version and installs nothing by itself. Connect the
    network, check again and update: it works.
19. **Failed install.** As in check 17, but first keep a file in the `current`
    folder of the installed app open in another program. The updater reports
    an error, then the old version starts on the Settings page with "Could
    not install MyGearPanel ...". Exit and start MyGearPanel: it installs nothing
    by itself. Close the other program and update again: it works.
20. **Silent connection.** As in check 17, but while the percent grows cut the
    internet behind the router (unplug its line, keep the network adapter of
    the computer connected). After about 30 seconds (about 60 when a delta
    package was downloading) the page says "Could not update: no data for 30
    seconds" with a "Try again" button. Connect the internet and click it:
    the update is installed.
21. **OLED live stats, lock and sleep.** With a SteelSeries Apex Pro plugged
    in and SteelSeries GG closed, open the keyboard page, switch to the tab
    "Display", turn "Show clock, battery and load on the display" on and pick values (e.g. Clock,
    Battery, CPU, RAM or GPU).
    The OLED updates at the chosen interval. Lock the session (`Win+L`) or put
    the computer to sleep: the display clears to black and stops updating.
    Unlock or wake: the live stats redraw (even if the battery level did not
    change). Turn the switch off or exit MyGearPanel: the display clears to black.
    *(Note: on a laptop with both integrated and discrete NVIDIA graphics,
    enabling NVIDIA GPU temperature may wake the discrete GPU.)*
22. **Apex Pro lighting and brightness.** With a SteelSeries Apex Pro plugged
    in and SteelSeries GG closed, start MyGearPanel with a fresh settings file:
    the keyboard's onboard lighting stays untouched and the Lighting tab shows
    "Onboard". Switch to "Static color", click the ready colors, adjust
    Brightness (`0..=100%`), type a code (`#rrggbb`) and drag on the color field:
    the drawing follows the drag, and the keys take each color once it is chosen.
    A row "Last used" offers these colors again, also after a restart.
    Brightness scales the static color down to off
    at 0%. Restart MyGearPanel: the saved static color and brightness are
    restored automatically. Put the computer to sleep and wake it with a static
    color active: the static color stays or is restored on wake. Switch back to
    "Onboard": the keyboard immediately returns to its onboard lighting
    profile, and restarting MyGearPanel leaves onboard lighting untouched.
23. **Turtle Beach headset.** With the headset switched on and Swarm II closed,
    start MyGearPanel: the headset is listed with its battery, and its settings
    stay as they were. With its page open, switch it off: within a few seconds
    it is listed as not connected; switch it on: within a few seconds it is
    back with its settings. Do the same with the page of another device open:
    it follows within a minute, or at once when its page is opened. Start
    Swarm II and show the window: a banner says that it runs, and Swarm II
    shows every setting. Quit Swarm II: the headset is connected again without
    a click. Change one setting on each tab (Sound,
    Microphone, Controls, Device) and put it back: the headset follows, and
    after hiding and showing the window the page shows the same values. Drag
    a band of each equalizer: the value follows the mouse, and after the
    release the preset is "Custom"; choose a preset: all bands move to it,
    and "Custom" stays beside the presets. Choose it: the bands go back.
    Mute the microphone by moving it with the Microphone tab open: within a
    second a badge beside the title and an icon in the device list say so, and
    both go away when it is unmuted. The icon does the same while the page of
    a mouse is open. Turn the wheel or press the button: the page follows
    within a second. Unplug the transmitter with the window open: the CPU use
    in Task Manager stays near zero.
24. **Corsair K100 RGB.** With iCUE closed, start MyGearPanel: the keyboard is
    listed with its brightness and polling rate, and nothing on it changes. Drag
    the brightness slider and let go: the lights change once, without a flicker,
    and the keyboard keeps typing.
    Drag it again and press Escape before you let go: the old brightness is back.
    Choose another polling rate: the page says for a moment that the keyboard
    is restarting, then it comes back with the new rate and types; from 2000 Hz
    on a line under the rates says that the processor has more work. Unplug it:
    the page says that it is not connected. Plug it in: both values are as
    before. Start iCUE and use the lighting: a banner says
    that iCUE runs, the controls are disabled, and the CPU use of MyGearPanel in
    Task Manager stays near zero. Quit iCUE: the keyboard is connected again
    without a click. Put the old values back.
25. **Explanations.** On the page of a mouse click the "i" beside a name: the
    explanation opens above it and nothing on the page moves. It closes with a
    second click, a click elsewhere (which also does what was clicked), Escape,
    Tab and the mouse wheel.

26. **Corsair K100 RGB controlled by MyGearPanel.** With iCUE closed, open the
    page of the keyboard and click "Let MyGearPanel control it" (tab "Lighting" or
    "Keys", or "Controlled by" on the tab "Device"): within a
    second all lights take the chosen color, and the keyboard keeps typing. Pick
    another color and drag on the color field and the strip beside it: the drawing
    follows, and the lights change once, when you let go. Hold an arrow key on the field:
    the lights follow, and one "Undo" takes it all back. Pick each row of
    keys, the edge, the logo and the ring of the wheel on the drawing and color
    them: exactly these light up. "Undo" brings the last colors back. On the tab
    "Keys" pick the wheel on the drawing and try every function of the wheel in a browser with a long page and
    music in the background. Press G1 to G6 in a program that shows key names:
    F13 to F18, each released when you let go. Leave the keyboard for three
    minutes: the color stays. Lock the desktop: the color stays (check 42).
    Let the computer sleep and wake it: the color is back. Close MyGearPanel from the tray: its own
    lights are back at once. End it in Task Manager instead: they are back
    within about a minute and the keyboard types all the time. Start iCUE while
    MyGearPanel is in control: iCUE takes over without an error; quit it: the
    color is back. Unplug the keyboard with a G key held down, and lock the
    desktop with one held down: no key stays pressed. The log in `%APPDATA%\MyGearPanel\logs` names no key. Choose "The
    keyboard" at the end.
27. **Keys and shortcut lock of the Corsair K100 RGB.** With MyGearPanel in
    control, open the tab "Keys". Give Caps Lock the shortcut Ctrl + C: it
    copies and no longer switches capitals. Give another key the letter A and
    hold it: after half a second it repeats. Give the wheel button "Mute" and G1
    "Louder", and try both. "Default" brings each key back. Pick the padlock
    on the drawing: the card below says what it locks. Press the padlock
    button: it turns red and the Windows key does nothing; press it again: the
    key works. Lock and unlock the desktop with the shortcuts locked: the button
    is still red. Hold a key with a Ctrl shortcut and lock the desktop with
    Windows + L on another keyboard or from the start menu; let go and unlock:
    Ctrl is not stuck. With Caps Lock changed, quit MyGearPanel: Caps Lock works as
    usual again. End it in Task Manager instead and note what Caps Lock does
    after two minutes; after the next start and quit it works in any case. Do
    the same with the shortcuts locked: note whether the Windows key works after
    two minutes; after the next start and quit it works, and the lock is off.
28. **Macros of the Corsair K100 RGB.** With MyGearPanel in control, open the tab
    "Keys", pick G1, choose "Macro" and click "Record". Type a word with a
    capital letter and press the Windows key and Alt + Tab: nothing is typed
    anywhere and no window changes. Turn the wheel: nothing happens. Click
    "Stop": the line "Recording" names the keys, and all keys type again.
    Press G1 in an editor: the word appears. Try "Once", "While held" and "Until
    pressed again", the recorded pauses and fixed ones of 10 and 300 ms. With the recorded ones click
    a bar of the time line, give it other times and remove another one: the next
    press of G1 plays it that way, and no key stays pressed. Choose "Several times" with
    3: one press of G1 plays the macro three times and no more. With 255 press G1 again
    meanwhile: it stops at once, and no key stays pressed. While a macro plays
    until it is pressed again, lock the desktop, unplug the keyboard, start iCUE
    and quit MyGearPanel, each in turn: no key stays pressed. Start a recording
    with Enter: Enter is not stuck. Click keys on the
    drawing: each sinks for a moment and comes back. Click "Play": a line moves
    through the time line, the keys sink on the drawing, and nothing is typed. Record
    Shift and W and choose "Hold until pressed again": in a game, press and let go of G1
    and you run until you press it once more; in an editor one W appears and does not
    repeat. Then no key stays pressed. While the keys are held, do each of these in turn
    and check the same: lock the desktop, unplug the keyboard, change the profile, click
    "Record", let another program take the keyboard (iCUE), quit MyGearPanel. End
    MyGearPanel in Task Manager while the keys are held: they stay down for Windows until
    you press and let go of them by hand. Press and let go of W on the keyboard while G1
    holds it: note whether you stop running until the next press. The sign beside
    "Playback" opens a note on games, and choosing a way to play moves nothing at the
    smallest window size. End recordings by closing the window, by
    opening another tab, by clicking another program and by waiting a minute: the
    keyboard types again each time. Hold a letter while a recording ends: note
    whether it types once, and that it does not repeat after you let go. End
    MyGearPanel in Task Manager while recording and note when the keys type again. The
    log names no key.
29. **Profiles of the Corsair K100 RGB.** With MyGearPanel in control, click
    "Add" beside the name of the keyboard: profile 2 is chosen and nothing else
    changes. Give it another color, wheel function and work for G1. Press the
    profile button of the keyboard: colors, wheel and G1 change with each press,
    also with the window closed to the tray. Give G1 the letter A in one profile
    and Ctrl in the other, hold G1 and press the profile button: no key stays
    pressed. The same with a macro that plays until it is pressed again: it
    stops. Give "Next profile" to another key and "Nothing" to the profile
    button, and try both. Click "Delete": the question stands in the same row and
    nothing moves; "Cancel", another tab and closing the window to the tray close
    it; "Delete" removes the profile. Restart MyGearPanel: the same profile is
    chosen.
30. **Lighting effects of the Corsair K100 RGB.** With MyGearPanel in control,
    choose "Breathing", "Color cycle" and "Wave" on the tab "Lighting" under
    "Effect", each at
    every speed: they move evenly and never flash. The wave goes in the chosen
    direction, also with two colors, and "Like the keys" at "Edge, logo and
    wheel" brings these lights in, "Own colors" out. Nothing on the page moves, and a color picked on
    the drawing meanwhile is there again with "Static". Choose "Key glow" and
    type quickly in an editor: each key lights up and fades, no letter is
    missing or typed twice, and modifiers and Fn light up too (note keys that do
    not). G keys, changed keys, a macro and the wheel (brightness) work without a
    noticeable delay during a fast wave. Press the padlock button: it is red in
    every effect. Record a macro during "Key glow": the keys glow but do
    not type, and after "Stop" they do both. Hammer on one
    key, about five times a second: it stays lit and does not flash. Change speed, direction and color
    of each effect: it goes on without a flash. While you drag a color, the drawing (or
    the sample beside the field) has it already, the keyboard not yet. Give two profiles different
    effects and press the profile button: the other effect starts at once. Lock
    the desktop, let the computer sleep, unplug the keyboard, start iCUE, each in
    turn: afterwards the effect is back. Note the processor load of MyGearPanel
    in Task Manager with a fast wave, and with "Static" that it is 0 %. Restart MyGearPanel: the effect is still chosen. The log names no key.
31. **More lighting effects of the Corsair K100 RGB.** As in check 30, choose
    "Ripple", "Rain", "Sweep", "Spiral" and "Twinkle", each at every speed. Type
    quickly with "Ripple": a ring grows from every key, nothing is missing or
    typed twice, and the lights are still three seconds after the last key. Hammer
    on one key, on two in turn and on W, A and D in turn: the lights around them do
    not flash. The
    drops of "Rain" fall towards you in both colors, the line of "Sweep" goes to
    the right and back, "Spiral" turns around the middle of the keyboard, with
    the rainbow and with two colors, and with "Twinkle" single keys softly light
    up. The whole keyboard never flashes, and with "Rain" and "Twinkle" no
    single key does. "Ripple", "Rain", "Sweep" and "Twinkle" go over your own
    colors. Change the speed and the colors of each: it goes on without a jump. "Like the keys" at "Edge,
    logo and wheel" works with each. Note the processor load of MyGearPanel in Task
    Manager with a fast rain and while you type quickly with "Ripple".
32. **Fire, aurora, gradient, heat map and sparks of the Corsair K100 RGB.** As in
    check 30, choose "Fire", "Aurora", "Gradient", "Heat map" and "Sparks", each
    at every speed it has. The flames of "Fire" rise from the space bar and get
    darker on the way, the bands of "Aurora" drift slowly, with two colors and with
    the rainbow, and "Gradient" stands still in all four directions. No key
    flashes, also not when you hammer on one with "Sparks". Type a text with
    "Heat map": the keys you press often take the second color, and a minute after
    the last key all have your own colors again. Choose "Static" and "Heat map"
    again: it starts cold. Go to another profile with "Heat map": the keys stay
    warm. Nothing is missing or typed twice. Pick a color for
    "Fire", choose "Aurora" and go back: each effect has its own colors until you
    pick one, and then keeps yours, also after a restart with another effect. Note the processor load of MyGearPanel in Task
    Manager with a fast fire and while you type quickly with "Sparks", and that it
    is 0 % with "Gradient" and with a cold heat map. The log names no key.
33. **Rainbow around the edge of the Corsair K100 RGB.** With MyGearPanel in
    control, choose "Rainbow" at "Edge, logo and wheel" on the tab "Lighting" under
    "Effect". The rainbow runs evenly around the keyboard, up on the left, to the
    right at the top and down on the right, without a gap or a jump at the corners;
    the ring and the logo change with it, each in one color. The drawing shows the
    same. The keys go on as before, with "Static", "Gradient", a fast wave and
    "Heat map". Change the effect, its speed and the profile: the rainbow does not
    jump. "Own colors" brings the colors back that you gave these lights. Restart
    MyGearPanel: the choice is still there. Note the processor load of MyGearPanel
    in Task Manager with "Static" and the rainbow, and that it is 0 % again with
    "Own colors".
34. **Lights on the drawing of the Corsair K100 RGB.** With MyGearPanel in
    control, open the tab "Lighting" and compare the drawing with the keyboard:
    colors, edge, logo and ring agree. Choose each effect: the drawing moves
    like the keyboard; those that have a small keyboard on their tile start with
    sample keys (check 36). Note the processor load of MyGearPanel in Task Manager with a
    fast wave while the page is in view, and that it falls with the tab "Keys",
    behind another active window, minimized, and with "Static" to 0 %. Turn
    "Animation effects" off in the settings of Windows: the drawing stands still,
    the keyboard goes on. Turn it on again, lock and unlock the desktop, then let
    the computer sleep and wake it, each with a moving effect in view: the
    drawing goes on without a click. Repeat at 125 % and 150 % scaling: every
    sign on the keys can be read.
35. **Drawing of the Apex Pro.** With a US SteelSeries Apex Pro plugged in and
    SteelSeries GG closed, open the tab "Lighting" and choose "Static color". Compare
    the drawing with the keyboard: every key, the screen, the roller and the media
    key with its lit line are where they are on it, and color and brightness look
    alike, also at 10 % and 0 %. Clicking on the drawing does nothing and Tab
    skips it. With "Onboard" the drawing is not lit. On the tab "Display" turn
    the live stats on: the drawing shows the same as the screen and changes with it.
    Turn them off: both are dark. Lock and unlock the desktop with them on:
    both show them again.
36. **Pressed keys on the drawing of the Corsair K100 RGB.** With MyGearPanel in
    control, choose "Key glow", "Ripple", "Sparks" and "Heat map" in turn on the tab
    "Lighting" under "Effect". Sample keys light up on the drawing. Press keys on
    the K100: the samples stop, and the drawing shows the same as the keyboard,
    without a noticeable delay. Choose another effect: samples again. Start
    typing, then click into an editor beside the window: the drawing is empty at
    once and stays so while you type there. Click back on MyGearPanel: nothing of
    what you typed shows, also with "Heat map", which follows the keys again only
    when those from the editor are cold (about a minute), and with the other
    effects after up to about 5 seconds. Do the same with
    Alt+Tab, the Start menu, a UAC prompt (type in its password field, then cancel), a minimized window, the menu of the
    tray icon and a locked desktop. Open another tab and come back: samples again.
    "Colors" and the control switched off show no pressed keys, and with "Animation
    effects" off in the settings of Windows the drawing stands still. Note the processor load of
    MyGearPanel in Task Manager while you type quickly with "Ripple", in this window and in
    another one. The log names no key.
37. **Indicators of the Corsair K100 RGB.** With MyGearPanel in control, open
    "Indicators" on the tab "Lighting": the padlock is switched on, Caps
    Lock is off, and neither is lit on the drawing. Switch Caps Lock on there: with
    small letters its key keeps its own color. Press the key on the K100
    many times, slowly and quickly: it is white exactly while capitals are typed,
    also with a fast wave, "Key glow" and own colors, and the drawing agrees at once in
    "Colors", "Effect" and "Indicators". Do it while an editor beside the window has the focus, while a
    program that runs as administrator has it, and with MyGearPanel closed to the tray.
    Give Caps Lock to G1, then to a macro, and other work to the Caps Lock key itself:
    the light still tells the truth. Press Caps Lock on the lock screen, unlock; let the
    computer sleep and wake it: the light is right at once. This also proves that Windows
    gives this program a fresh answer, which it does not promise. Press Caps Lock on
    another keyboard: note that the K100 follows only after its own key was pressed. Press the
    padlock button with its indicator on and off: the lock works both times, the red
    light shows only with it. Choose different indicators in two profiles and change the
    profile. Restart MyGearPanel: the choices are still there. The log says nothing of
    Caps Lock, and with "Static" the processor load is 0 %.
38. **Music on the Corsair K100 RGB.** With MyGearPanel in control, choose "Music"
    on the tab "Lighting" while nothing plays: the keys show your own colors, dimmed, and
    the drawing shows an example. Play music in another program: the bars follow it, bass
    on the left and high tones on the right, and with the window of MyGearPanel active the
    drawing agrees with the keyboard. Try quiet and loud songs, fast beats, both ways to
    color the bars, and each choice for the edge: no key flashes quickly, also not in red. Stop the music:
    the bars come down within about a second. While it plays, type, turn the wheel and
    press G keys: all work at once. Change the default output device (speakers, then
    headphones), then the sample rate of the device in Windows, and unplug it: the
    bars go on with the next output. Let a program use the output for itself
    alone: the bars rest, and they come back after it, at the latest when you choose
    the profile again. Lock and unlock the desktop, let the computer sleep and wake it: the bars
    follow again. Choose another effect, and another profile: they are gone at once. In
    Task Manager, with MyGearPanel closed to the tray, note the processor load while music
    plays, and that it is 0 % in silence. The log names no sound and no device.

39. **Explanations of the lighting effects.** With MyGearPanel in control, open the
    tab "Lighting" under "Effect". Rest the mouse on the sign of each tile (a small
    keyboard, a note or an "i"): the explanation opens after a moment and closes when
    the mouse leaves the sign; resting on the rest of the tile opens nothing. Move
    quickly over the signs: nothing flashes. Click a sign: the explanation stays
    without choosing the effect, and a second click, Escape or a click elsewhere
    closes it. Do the same with music playing and "Music" chosen, with a touch
    screen if there is one, and with "Animation effects" off in the settings of
    Windows. With Tab go to a tile, press the right arrow key and Space: its
    explanation opens; the left arrow key goes back. Rest the mouse on a
    sign while you type digits into a field and while a macro is being recorded:
    the explanation opens, and the typing or recording goes on.
40. **Scroll bar.** Make the window so low that a page does not fit. A slim bar
    shows at the right edge, and the content fades out at the bottom. Under the
    mouse the bar gets brighter and wider. Drag it, also with the mouse beside the
    window: the page follows and stops at its ends. Click above and below the
    thumb: the page moves by nearly its height. Open an explanation and use the
    bar: it closes. On the page of a mouse make the window higher: the bar goes
    and nothing else moves (in a wide window the page also gets wider with the
    height). With more devices than fit, the list in the sidebar has a bar of its own.
41. **Maximized window.** Maximize the window on a large screen: the page stands in
    the middle, and "Effect" of a keyboard with a drawing fits without scrolling.
    Go through the tabs, choices and effects: nothing jumps. Drag the edge of the
    window slowly from narrow to wide and back, once with an explanation open:
    nothing flickers, and what was chosen, focused or open stays so. Do it also
    with a mouse, a headset and in the settings. Choose the devices one after the
    other: all pages are equally wide.
42. **Locked desktop with the Corsair K100 RGB.** With MyGearPanel in control, give
    the letter A other work, choose "Wave" and press Windows + L: the wave goes on.
    Type the password on the lock screen, also with the letter A: every key writes what
    is printed on it, and after the unlock A does its other work again. Try the volume
    roller and the media keys there, and the wheel with "Keyboard brightness". Do it with "Ripple"
    and "Key glow": no light follows the password. With "Music" the bars go on. With the
    indicator of Caps Lock on, press Caps Lock on the lock screen: its light stays off,
    and is right after the unlock. Hold G1 while you lock: no key stays pressed. Let the
    locked computer sleep and wake it: the lights are back before the unlock. Note
    whether the computer still goes to sleep by itself with "Wave" and with "Music", and
    the processor load after ten locked minutes.
43. **Battery history.** Use a mouse for a day with MyGearPanel running, then open
    its Battery tab: the chart goes from the first start to now, it is thin and grey
    for the night, and nothing is drawn while MyGearPanel was closed or the computer
    slept without noticing it. Move the mouse over the chart: the time and the level
    follow it, also at both ends. Charge it with the tab open: the line gets green
    with a bolt, "Last charge or swap" says today afterwards, and after
    about five percent of charging the hours until it is full show. Before about five
    percent of use the card says "Not enough data yet" and counts them, also when
    MyGearPanel was closed in between; then it tells the hours. Compare them
    with how long it really lasts. Choose another polling rate, or on a keyboard another
    brightness: it starts to count anew, and with the old value the hours are back. After three days of
    use the card says until which day the battery lasts, and a dashed line goes on after
    "Now". Charge it once with MyGearPanel closed: "How long the battery lasted" begins a
    new line, and so it does when you put a full battery into a headset that takes another one. Do the same with a headset, and note what it reports when it is full and still
    on the cable.
44. **SteelSeries Arctis Nova 7 Wireless.** With the transmitter plugged in and
    the headset switched off, start MyGearPanel: the headset appears in the
    sidebar as not connected, with no battery level. Switch the headset on: it
    turns connected and shows its battery level, taskbar widget, and its
    onboard Sound, Microphone and Device settings. Change volume limiter,
    microphone sensitivity, microphone monitoring (sidetone), game and
    microphone 10-band equalizers (±12 dB) and presets, auto shut-off,
    mute light brightness, Bluetooth on power-up and Bluetooth call audio: each
    change takes effect and stays after waiting a few seconds and switching the
    headset off and back on. While audio is playing, switch between several
    equalizer presets or drag bands in quick succession: audio changes smoothly
    without repeated crackles, and saving happens once about 2 seconds after
    the last change (or at once on exit). Switch the headset off within those
    2 seconds after a change: when it is switched back on, the page shows the
    previously saved values reported by the headset.
    Press the microphone mute button on the headset: the badge "Muted" on the
    tab "Microphone" appears and disappears with it at once, and also shows
    immediately when the headset connects while muted. Plug the
    USB-C charging cable in and out: the charging state updates live. With the
    headset on and untouched, MyGearPanel stays at 0 % CPU.
    Move a few bands of an equalizer, then choose a preset: "Custom" stays beside the
    presets. Close MyGearPanel, start it again and choose "Custom": the bands are where you
    left them and it sounds as before. The same for the other equalizer. In
    `%APPDATA%\MyGearPanel\backups` is `headset-1038-22a1.bak` with what the headset had
    stored before the first change.
45. **Dark Project ALU104 Onionite.** Close the web page of its maker and rename
    `keyboard-0c45-80cc.bak` in `%APPDATA%\MyGearPanel\backups` if it is there. Note the
    sleep time and the light (effect, brightness, speed, color), to put them back at the end.
    - *Receiver.* With the switch on 2.4G and the receiver unplugged, start
      MyGearPanel and plug the receiver in while it runs: within a few seconds the
      keyboard is listed once, with "Wireless receiver" and its battery, and has a widget
      on the taskbar. It has the tabs "Lighting", "Keys", "Snap Tap", "Battery" and "Device". Nothing on the keyboard
      changes, it does not blink, and there is no backup file yet.
    - *Sleep and wake*, on the receiver. Open its page and leave the keyboard alone until
      its light goes out. The page follows within about 20 seconds, the sidebar on another page
      within about 40 seconds, and with the window hidden the widget on the taskbar within about
      a minute and a quarter. Asking must not
      keep it awake: the light goes out after the sleep time as without MyGearPanel. Change
      the sleep time right after the light went out: the control goes back and a message
      says that it failed. If the notice is there already, nothing can be changed: skip the
      change and repeat the sleep later. The page then says that the keyboard does not
      answer, with every reason and what to do. The last battery level and the sleep time
      stay readable, and nothing on the tabs "Lighting" and "Device" can be changed. The
      page of another device reacts at once meanwhile. Press a key: within a few seconds the
      keyboard is back, and the change that failed is not made. Let it sleep again, press a
      key while the session is locked, and unlock: it is connected within a few seconds.
    - *Start while it sleeps.* Start MyGearPanel while the keyboard sleeps: it is listed as
      not connected and all tabs have the notice; the tab "Device" has nothing else, and on the
      tab "Lighting" the drawing is dark and no effect is chosen. With
      a battery history from before, the tab "Battery" has the card "Time left" with "Not
      connected" and the chart. Without one (rename `battery.dat` in `%APPDATA%\MyGearPanel` while
      MyGearPanel is closed, and put it back at the end) that card is missing, and only the
      one with the low battery level is there. Press a key: the values come.
    - *Sleep time.* Move the slider and let go once: the new time stays, also after a
      restart of MyGearPanel. Note how long the first change takes and whether the light
      blinks. Set 1 minute on the receiver and press a key: the light goes out after about a
      minute. Switch "Sleep" off: a line warns about the battery. Switch it on: the last
      time is back. Hold an arrow key on the slider: it moves one step.
    - *Pairs of keys.* Open the tab "Snap Tap" on the receiver: the pairs are there within a
      second, each with a button, and nothing moves on its own. Click "New pair": the drawing
      comes, with a dot on the keys of pairs. Click Fn, a key above the number pad, a key of a
      pair and a key that does something else: a line says why it cannot be paired, and nothing
      moves. Click a free key and then another one: nothing is sent, and no tile is chosen. Hold
      both: the ball stays in the middle and the text names both. With Space as one of the two,
      holding it keeps both picked. Click "Latest": the drawing goes, the tile is chosen at once,
      and the two big keys play once what it does. Press one of them meanwhile: the example ends.
      Hold the first key, press and let go of the second: the ball rolls to the one that works,
      without swinging, and the letters in a text field of another window change in the same way.
      Do it for all four tiles; with "Neither" the text says at once that both give nothing. Hold
      a key and click another window: the big key comes up. Escape and "Cancel" give up a new
      pair. Click "Separate": both keys work again together, and the next pair is shown.
      Double-click it: only one pair goes. Double-click "Cancel" of a new pair: no pair goes.
      With "Animation effects" off in Windows no example is played, and the ball jumps. Restart
      MyGearPanel: the pairs are the same. Do one pair on the cable too.
    - *Pairs, Fn+S.* Before Fn+S was ever pressed the tab "Snap Tap" says "Not known yet" on the right
      of the title and that Fn+S shows it. Press Fn+S: within a second it says "On" or "Off", and the pair
      does the same. Press it again: the other one. Restart MyGearPanel, and move the switch to the
      cable: the state stays. On the cable press Fn+S and note whether the sign follows. With "Off"
      a pair can still be added, changed and separated. Put "Snap Tap on/off" on Fn+G and "Nothing" on
      Fn+S in the tab "Keys": the line names Fn+G. Take it off Fn+G too: the line says that no key with
      Fn has it. Put both back to "Default".
    - *Pairs, both keys arrive.* With Snap Tap off, but "On" or "Not known yet" shown (press Fn+S while
      MyGearPanel is closed), hold A and D for half a second and let one go: the line says that both
      keys arrive, and "On" has no check mark. It goes away with Fn+S. Hold A and D, press Fn+S to
      switch Snap Tap on and let them go: the line does not come. With Snap Tap on it never comes, however long you hold them.
    - *Pairs, asleep.* Choose another tile right after the keyboard fell asleep: the old one
      is back, a message says that it failed, and the pairs stay in view, muted. Press a key:
      they are read again and can be changed. Start MyGearPanel while the keyboard sleeps:
      the tab says that the pairs were not read yet, not that there are none. Press a key:
      they come.
    - *Keys.* Open the tab "Keys" on the receiver: the drawing can be used within a second. Pick
      a key of the number pad and give it, one after another, another key, a shortcut with Ctrl
      and Shift, a media key, "Back" of the mouse, "Lights off" and "Nothing": each is
      chosen at once and works in another window. "Default": it types its digit again, and the
      dot is gone. While a key is chosen on the drawing, click Fn: a line says that it cannot be
      chosen. Restart MyGearPanel: what the keys do is the same.
    - *Keys with Fn.* Choose "With Fn": the drawing shows the shortcuts and the list below has
      the same. Put "Lights off" on Fn+G: Fn+G switches the light off, and "All
      shortcuts" goes back to the list, which has it.
      Change Fn+Print Screen and take "Default": it switches the light off again. Make a
      shortcut of a letter itself, Fn+C as Ctrl+C. F1 with Fn: a line says that it cannot be
      changed. Pick Fn+Del and read the warning; press the button only if you want to lose the
      reset, because MyGearPanel cannot bring it back. Put "Bluetooth 1" on another key: it
      changes the connection as Fn+1 does.
    - *Keys and pairs.* Pick a key of a pair without Fn: a line leads to "Snap Tap", where its pair
      is shown. Click "New pair" and a key with other work there: the button leads back with that key picked.
      Pair two keys and open "Keys": both are shown as a pair.
    - *Keys, not taken.* Choose other work right after the keyboard fell asleep: the old one is
      back and a message says that it failed. With the page open, change the same key on another
      computer or on the page of the maker, then in MyGearPanel: nothing is replaced, and the
      message says that the keys were changed meanwhile.
    - *Macros.* On the receiver, open "Keys", pick Pause, choose "Macro" and record a short word
      with a capital letter (Shift and a letter) in it. Each key shows on the time line as it is
      pressed and does nothing else on the page. Correct one time, then click "Save in the
      keyboard" and note how long it takes. Close MyGearPanel and press Pause in a text editor: the
      word is there and no key stays down. Do the same for a key with Fn.
    - *Macros, ways to play.* Try all four. "Hold until pressed again" with Shift and a letter:
      both stay down until the next press. "Until pressed again": it stops with the next press, and
      also when you open a page of this keyboard. "Several times" with 3: exactly three. With
      255: note whether a second press stops it; nobody has measured that, so the page
      promises nothing. After each: type a few letters, no key is stuck.
    - *Macros, drafts.* Record one and do not save it. Pick other keys, the other layer and
      another tab and come back: it is still there, and Pause does what it did. Choose "Default" on a
      key with a saved macro: the key works as usual and the bar has more room.
    - *Macros, a change that breaks off.* Save one right after the keyboard fell asleep: a line says
      that it was not saved, the draft is still there and a second click after a key press saves it.
      Unplug the receiver in the middle of a save, and once more close MyGearPanel in the middle
      of one: afterwards the page says that a change was not finished, and no other key and no
      pair can be changed. "Finish the change": the key plays the macro. Break one off again and choose
      "Remove all macros": it asks first, and then every key with a macro works as usual.
    - *Macros, cable and Bluetooth.* Save and play one on the cable. On Bluetooth nothing can be
      changed, and the saved one still plays.
    - *Macros, what is recorded.* Record each of these and look at the time line. Left Shift held,
      then right Shift, then a letter; the same with both Ctrl and both Alt keys. With Num Lock on:
      Shift held, 7 and then 4 of the number pad, Shift let go: one press of Shift around both.
      The same with 7 and 4 overlapping, with the pad key held long, with Shift let go
      before the pad key, with the right Shift, and with Num Lock off. AltGr with a letter: no Ctrl; left
      Ctrl and then right Alt pressed apart: both. Alt alone, Alt with a letter, F10: no menu opens
      and nothing sounds. Print Screen, also with Alt, Pause, Caps Lock, Num Lock. A volume
      key is left out. A dead key of the keyboard layout, then a letter. Tab, Escape and the arrows
      move nothing on the page.
    - *Macros, how a recording ends.* Alt+Tab, Shift+Alt+Tab, and a letter with Alt before
      Alt+Tab: it ends, a line says why, and neither Alt nor Shift of the switch is in the macro. The
      Windows key, Win+V, Win+Shift+S, Win+L and back, Ctrl+Alt+Del and back: it ended and no
      key is stuck on the drawing. Alt+F4 closes the window. A minute without a key: it ends and says
      so. Enter or Space held on "Record" and on "Stop": nothing starts again.
    - *Shift on the drawing.* Without a recording, hold Shift and press 7 and 4 of the number pad with
      Num Lock on: Shift stays down on the drawing.
    - *Debounce*, on the tab "Device". Drag over the bars and let go: the level stays, also after a restart of
      MyGearPanel. Hold an arrow key: it moves one step. Note whether the light blinks.
    - *Light, first change.* Close MyGearPanel, delete the line `0c45:80cc.stored_light` in
      `settings.ini` in `%APPDATA%\MyGearPanel` if it is there, and give the light one color, not the
      rainbow, on the page of its maker (close that again; a color from Fn is told). Start
      MyGearPanel and open the tab "Lighting": it asks for a color, none is chosen, and the
      effects, the brightness, the speed and the direction cannot be changed. The keyboard
      did not blink. Choose a color: the keyboard blinks once and has it, the question is
      gone, and the rest works. Restart MyGearPanel: the color is still known, and nothing
      blinks.
    - *Light, one pass over the page*, on the receiver. Compare keyboard and drawing for every one
      of the 19 effects, first in the rainbow, then in one color: the same movement, the same
      way, about the same pace. For the five with the small keyboard on their tile press keys:
      the keyboard answers as the explanation says, and the drawing goes on with its example.
      "Static" and these five in the rainbow are part of it: what the keyboard shows then was
      never seen. Also go from an effect in one color to "Color cycle" and to "Colorful". For
      each effect with a direction choose both and compare what the name says: "Wave",
      "Slanted stripes" and "Flowing" right and left, "Curtain" down and up, "Rotating"
      counterclockwise and clockwise. The second one of each was never seen. Try the slowest
      and the fastest speed of one effect, and every step of the brightness. After every
      change: exactly one blink, no message, and the control stays where it was put (the
      keyboard gives back what was written). Click on the chosen effect again: no blink.
    - *Light, a color.* Drag on the color field for some seconds: the drawing and the sample
      follow and the keyboard does nothing; let go: exactly one blink. Drag again and press
      Escape: no blink, and the old color is back. Hold an arrow key on the field: one blink.
      Drag the strip down to black and up again: the same hue comes back. Move the hue while
      the color is black: no blink. Click on the color that is chosen: no blink. Type a code and,
      without Enter, click a color of "Last used": that color stays (two blinks: the code is sent first). While the
      keyboard sleeps, the card is dimmed and nothing can be chosen.
    - *Light, controls.* Drag the brightness and let go: the drawing follows, the keyboard blinks
      once, at the end. Hold an arrow key on it: one step, one blink.
    - *Light off and on.* Move the brightness to 0 %: the keyboard is dark, and so is the
      drawing. Restart MyGearPanel: still dark, 0 %, the effect from before is still
      chosen, and nothing blinks. Raise the brightness: the same effect comes back in the same
      color. Do this once from an effect in the rainbow and once from one color. Then choose
      another effect with Fn, turn the brightness down to its end with Fn: the
      keyboard is dark, the page says 0 %, and raising it there brings that effect back.
    - *Light changed with Fn.* With the page open on another tab or device, change effect,
      brightness and speed with Fn, and go back to the tab "Lighting" through the page of
      another device: it shows the new values. Then do it with the tab "Lighting" open: the
      page follows within about 5 seconds, without a blink. It does so for 30 seconds after
      you came to it or after the last change; go to another window and back to start anew.
      Leave that tab open: the keyboard falls asleep, at most 30 seconds later than usual.
      Change one thing in the app: the others stay.
    - *Color changed with Fn.* With the tab "Lighting" open and an effect that has a color, press
      Fn+Enter some times, with 7 seconds between: the page shows each color, then the rainbow. Stop
      at one, change the brightness in the app: the color stays. Choose another color in the app: it is
      shown and lit. Press Fn+Enter again, close the window, restart MyGearPanel: the page shows
      the color that is lit.
    - *Light, key colors.* While an effect runs, open "Colors": the drawing shows the stored
      colors, a note names the effect, and the keyboard does not blink. Click "Turn on": the
      keyboard shows what the drawing shows, and the note is gone. Pick W, A, S and D, by a
      frame and by the button, and choose a color: only these keys change. Drag on the color
      field: the drawing follows, and the keyboard changes once, when you let go. Hold an arrow
      key on the field: one step. Click "Deselect", choose a color: every key has it. "Undo"
      brings back one change after the other. Change the brightness, also to 0 % and back: the
      view stays, and so do the colors. Choose an effect under "Effect", then "Undo" under
      "Colors": the drawing changes, the effect goes on. Choose a color: the colors are on
      again. Restart MyGearPanel: the page shows the same colors. Do one color and "Turn on" on
      the cable too. Change a color right after the keyboard fell asleep: the drawing goes back
      and a message says that it failed. With a second keyboard that MyGearPanel controls
      connected, type on it and run a macro with it while you choose a color here: note
      whether a key or the macro is late or lost, as a change holds the device worker for
      about 1 s.
    - *Light while it falls asleep.* Change the light right after the keyboard went dark by
      itself: the control goes back and a message says that it failed. After a key press the
      keyboard has its light from before. If another color was chosen, the page may ask for the
      color again.
    - *Light over the cable.* Move the switch to the cable and change the effect, the direction,
      the color and the brightness once each, and switch the light off and on: as on the receiver.
    - *Backup file.* It appeared with the first change, ends with the line `end`, and holds
      the values from before the change. A later change does not touch it. The log names
      it only as saved.
    - *Restore.* Note the light. Change the light, the work of a key, a shortcut with Fn, the
      color of a key and the sleep time, and give another key a macro. On the tab "Device"
      click "Compare": exactly the changed parts are marked, the keyboard does not blink, and a
      note counts the key with the macro. Click "Restore": the parts turn to "Restored" one
      after another, the page and the keyboard have the old values, and the macro still plays.
      Change two parts again, click "Restore" and move the switch away in the middle: the card
      says what is missing. Move it back and click "Try again": all is back. The file has the
      same date and content as before.
    - *Cable.* Plug the cable in with the switch on 2.4G: still one keyboard on the
      receiver, and its page says "charging" within about 5 seconds. Leave the page open
      and move the switch to the cable: within a few seconds, without a click, the same
      single keyboard says "Cable" and charges, with the receiver plugged in and without
      it. Change the sleep time there too: set to 1 minute it stays lit for longer than
      that and stays connected. Set it back.
    - *Bluetooth.* Pair the keyboard in Windows first. With the page "Lighting" open and the
      receiver plugged in, move the switch to Bluetooth and press a key: the same single
      keyboard says "Bluetooth" without a click. Its last percentage stays and is replaced
      15 to 30 seconds later. The light and the sleep time are shown as before, cannot be
      changed, and a note asks for the cable or the receiver. The note on the tab "Battery"
      says that charging is not told. With a cable plugged in, the chart marks a charge once
      the level has risen by 3 points, about 15 minutes later.
    - *Sleep on Bluetooth.* Leave the keyboard alone until its light goes out: 30 to 45
      seconds later its page says that it does not answer. Hide and show the window and open
      its page again: it stays so. A key press makes it connected at once. With the window
      hidden, its widget may take 90 seconds to show that it sleeps.
    - *Start on Bluetooth.* Start MyGearPanel with the keyboard awake on Bluetooth: it is
      connected within 15 seconds, its level follows about 15 seconds later, and no effect is
      chosen on "Lighting". Start it with the keyboard asleep: not connected until a key press.
    - *From Bluetooth.* Move the switch to 2.4G and to the cable: each is shown without a
      click, and the settings can be changed again. Turn Bluetooth off in Windows while the
      keyboard uses it: not connected.
    - With the keyboard awake and untouched, on the receiver and on Bluetooth, and while it sleeps, MyGearPanel stays at 0 %
      CPU in Task Manager, unless the moving drawing on the tab "Lighting" is in view. Note the
      load with it, and that it falls to 0 % on another tab and with the window minimized.
      Another receiver or keyboard with the vendor ID `0C45`, if there is one, is not listed.

46. **The window gives its graphics back.** Close the window and open it from the
    tray; minimize it and restore it from the taskbar and with Win+D; do both after
    moving it to a second screen, and after locking the computer and after its sleep
    with the window closed. It is never white (its dark background may show for a
    moment), nothing is missing, and the taskbar still shows its preview while it is
    minimized. What it costs: `scripts/usage-check.ps1`.
47. **Sign-out and shutdown.** Change the DPI of a mouse and a choice in Settings and
    sign out at once: after the sign-in both are as you left them, and Windows did
    not wait for MyGearPanel. Do the same with a restart of the computer. A keyboard
    that MyGearPanel controls has its own light back at the sign-in screen, and the
    display of a keyboard is empty.
48. **Started next to a copy that runs as administrator.** Start MyGearPanel as
    administrator, then start it normally: a message says that it already runs as
    administrator, and there is still one tray icon. Start the second one with
    `--hidden`: nothing shows. Close the first one and start it normally twice: the
    window of the first comes to the front, without a message.
49. **MyGearPanel cannot run.** Only with a build that is made to fail: a message says
    why, in the language of Windows, and the log has the same line. A crash adds a line
    with its place in the code to the log, and nothing that was typed.
50. **Charged.** Do this once with each kind of device, with "Notify when charged" at
    "At 100%". Charge it from below 90 % until it is full, with the window closed: one
    notification "You can unplug it now" names it, at most some minutes late (a
    sleeping or locked computer, or a sleeping keyboard, delays it more), and no
    other one comes while it stays on the cable. Note the level and whether the
    device still says that it charges. Choose "At 80%", use it below 75 % and charge it again:
    the notification comes at 80 %. With "Off" none comes.
51. **Moving the battery chart.** On the Battery tab of a device with some days behind
    it, drag the chart to the right: the days follow the mouse, the period and "Now"
    appear beside the ranges, and it stops at the first reading. Go on outside the
    window and let go there; press Esc during another drag: the chart goes back.
    Turn the wheel over it with Ctrl held, and pinch with two fingers on a touchpad:
    the place under the mouse stays, down to 6 hours and up to all there is. Without
    Ctrl the page scrolls. "Now" and each range bring the usual view back. Do the same
    with the keyboard: Tab to the chart, arrows, Page Up and Page Down, Home, End, plus
    and minus.
52. **Held keys on the drawings.** On each tab with a drawing of a keyboard, press and hold
    keys one after another and several at once: they sink and get dark on the drawing and
    come up when you let go; a fast tap can be seen. Try left and right Shift, Ctrl and Alt,
    Enter and the arrows on both sides, and the number pad without Num Lock. AltGr does not
    move the left Ctrl. Tab, the arrows, Space, Enter and Alt+F4 do what they always do.
    Then see that no key stays down: both Shifts let go one after the other, Alt+Tab,
    Win+L, the Windows key, Win+V, Print Screen, a click on another window with a key held,
    and Ctrl+Alt+Del with Cancel (there Ctrl and Alt may stay down until the next key or
    movement of the mouse). Hold Shift and press a key of the number pad with Num Lock on:
    Shift may come up on the drawing, because Windows reports that. Ctrl+Num Lock moves Num
    Lock and not Pause. Type in another window beside this one: nothing moves. With
    "Animation effects" off in the settings of Windows, held keys go down all the same, and
    a click moves no key.

## Results

Run on 2026-12-20 and 2026-12-21. "Sandbox" is a clean Windows 11 in Windows
Sandbox with a simulated mouse and real pointer input; "sandbox, script" is
`scripts/ui-check.ps1` there, on 2026-12-21, at 100 % scaling: every case passed
three times in Windows PowerShell 5.1 and once in PowerShell 7. "Owner" is the
owner's desktop with a real mouse. "Not yet run" marks what is left.

| Check | Result |
| ----- | ------ |
| 1 Scaling | owner: OK; sandbox, script: place OK at 100 % only |
| 2 Explorer restart | sandbox: OK, the widget comes back; sandbox, script: OK, the same |
| 3 Auto-hide | owner: OK, slides smoothly with the taskbar; sandbox: OK (no slide animation there) |
| 4 Full-screen app | owner: OK; sandbox: OK, nothing over a full-screen window |
| 5 More widgets than fit | sandbox: OK, 4 of 7 shown and the tray icon appears; sandbox, script: OK, no overlap, the tray icon appears; the tooltip list is only unit-tested |
| 6 Exit while hidden | owner: OK; sandbox, script: OK, the process ends and the icon goes |
| 7 Second launch | owner: OK; sandbox, script: OK |
| 8 Low battery | owner's desktop, simulated mouse: OK, the notification shows with the tray icon hidden; once per drop is unit-tested; sandbox, script: OK, one notification at 15 % |
| 9 Mixed DPI | not yet run |
| 10 Widget click | owner: OK (opens the window); sandbox: OK (hides and shows it in turn); sandbox, script: OK, the same |
| 11 Tooltip, widget off | owner: OK |
| 12 Widget tooltip | owner: OK; sandbox: OK in the current Windows style |
| 13 Notification click | not yet run; maps to the tray icon's click (unit test) |
| 14 Start with Windows | not yet run; see also #21 |
| 15 Device not connected | owner: OK; sandbox, script: OK, muted without a fill in its place, and back |
| 16 Log folder | not yet run with the folder in `%APPDATA%`; owner, with the old folder in `%LOCALAPPDATA%`: OK, opens it in File Explorer |
| 17 Install an update | sandbox, 2026-12-22, packages in a local folder: OK, 0.1.0 to 0.2.0, the preferences file is unchanged; from GitHub Releases: not yet run, see also #21 |
| 18 Failed download | sandbox, 2026-12-22, a missing package instead of no network: OK, the reason and "Try again" show; without a network: not yet run |
| 19 Failed install | sandbox, 2026-12-22: OK, 0.1.0 starts again with the message, no retry at the next start, the next try installs 0.2.0 |
| 20 Silent connection | sandbox, 2026-12-22, a local server that goes silent, limit shortened to 5 s: OK, the check and the download give up with the message, "Try again" installs the update; with the internet cut behind a router: not yet run |
| 21 OLED live stats, lock and sleep | contributor's desktop (Apex Pro `1038:1610`), 2026-12-21: OK, OLED clears to black on sleep and app exit and redraws on wake; lock (`Win+L`): not yet run; dual-GPU laptop check: not yet run |
| 22 Apex Pro lighting and brightness | contributor's desktop (Apex Pro `1038:1610`), 2026-12-22: OK, fresh start leaves onboard lighting untouched, static color / presets / RGB / brightness verified across all 112 keys, restart restores saved static color and brightness, switching back to Onboard restores onboard lighting; sleep/wake: not yet run (re-sync on wake is unit-tested) |
| 24 Corsair K100 RGB | owner's desktop (K100 RGB by cable), 2026-12-25: OK, also with the texts about the restart and the processor load |
| 25 Explanations | owner, 2026-12-25: OK |
| 26 Corsair K100 RGB controlled by MyGearPanel | not yet run |
| 27 Keys and shortcut lock of the Corsair K100 RGB | not yet run |
| 28 Macros of the Corsair K100 RGB | not yet run |
| 29 Profiles of the Corsair K100 RGB | not yet run |
| 30 Lighting effects of the Corsair K100 RGB | not yet run |
| 31 More lighting effects of the Corsair K100 RGB | not yet run |
| 32 Fire, aurora, gradient, heat map and sparks of the Corsair K100 RGB | not yet run |
| 33 Rainbow around the edge of the Corsair K100 RGB | not yet run |
| 34 Lights on the drawing of the Corsair K100 RGB | not yet run |
| 35 Drawing of the Apex Pro | not yet run |
| 36 Pressed keys on the drawing of the Corsair K100 RGB | not yet run |
| 37 Indicators of the Corsair K100 RGB | owner (K100 RGB by cable), 2026-12-26: the lights of Caps Lock and of the shortcut lock are right on the keyboard; the drawing and the other steps: not yet run |
| 38 Music on the Corsair K100 RGB | owner (K100 RGB by cable), 2026-12-26: "Music" plays with real music; the other steps: not yet run |
| 39 Explanations of the lighting effects | owner, 2026-12-26: the explanations open and work with a real mouse; the other steps: not yet run |
| 40 Scroll bar | owner, 2026-12-26: the scroll bar works; the other steps: not yet run |
| 41 Maximized window | owner, 2026-12-26: the maximized window looks good; the other steps: not yet run |
| 42 Locked desktop with the Corsair K100 RGB | not yet run |
| 43 Battery history | not yet run |
| 44 SteelSeries Arctis Nova 7 Wireless | contributor's desktop (`1038:22A1`), 2026-12-26: OK, live connection state, battery, volume limiter, microphone sensitivity/monitoring, auto shut-off, mute light (Off/Low/Medium/High), Bluetooth on power-up and call attenuation verified; 2026-12-27: live microphone mute badge, volume limiter power-cycle persistence, 10-band ±12 dB game/microphone equalizers and presets, and debounced onboard save while playing audio verified (switching off within 2 s and computer sleep right after a change: not yet run) |
| 45 Dark Project ALU104 Onionite | owner's desktop (white, `0C45:FEFE` and `0C45:80CC`), 2026-12-27: OK, receiver plugged in while running, start while it does not answer, sleep and wake, sleep time over both connections, backup file, receiver to cable and back; the light: all 19 effects in the rainbow, directions except "Flowing" left, speeds 1, 3 and 5, one color, off and a restart, the steps of the brightness also with Fn, falling asleep after the light was followed, effect and color on the cable; the colors of single keys on the receiver: the first color while an effect ran, picked keys and groups, the brightness, an effect again; Bluetooth: start on it, its level, to the receiver and the cable and back, a charge that is not told; 2026-12-28, the backup on the receiver: compared, the keys, a shortcut with Fn, a key color and the light restored, broken off in the keys with the switch and finished with "Try again" while a key kept its macro; the color changed with Fn on the receiver: followed on the page, kept by a change of the brightness after a minute without a change, replaced by a color from the app (without the restart); not yet run: falling asleep on Bluetooth with the page open and with the window hidden, the other effects in one color, key colors: the button "Turn on" and falling asleep with "Colors" open, the pairs of keys and the debounce level on the page, the macros, a second controlled keyboard meanwhile, raising the light with Fn after it was switched off in the app, session locked, sleep switched off, Bluetooth turned off in Windows, start without a battery history |
| 47 Sign-out and shutdown | not yet run |
| 48 Started next to a copy that runs as administrator | a name that lets nobody in is unit-tested; Windows Sandbox runs everything as administrator, so the real case: not yet run |
| 49 MyGearPanel cannot run | sandbox, 2026-12-27, a build that crashes on purpose: OK, the log has the place and not the quoted text; the message: not yet run |
| 50 Charged | not yet run; the rule is unit-tested |
| 51 Moving the battery chart | not yet run by hand; the drag, the wheel and the keys are tested without a window |
| 52 Held keys on the drawings | not yet run |
