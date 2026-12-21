# Manual tests

> For: whoever changes the taskbar widgets, the tray icon or closing to the background. Contains: the checks that need a real desktop and a human, and what was already verified.

Run these on Windows 11 with a device that has a battery connected. Each check
says what you should see.

## Checks

1. **Scaling.** Set the display scaling to 100 %, 125 % and 150 % (sign out
   and in when Windows asks). The widget stays 72 × 32 dip, centred
   vertically on the taskbar, with its right edge left of the notification
   area and clear of other programs' items there.
2. **Explorer restart.** In PowerShell run `Stop-Process -Name explorer`
   (Windows restarts it). The widgets and the tray icon come back.
3. **Auto-hide taskbar.** Turn on "Automatically hide the taskbar". The
   widgets slide in and out together with the taskbar, as if they were part of
   it. The tray icon does not flicker (appear and disappear) meanwhile.
4. **Full-screen app.** Play a video full screen. No widget on top of it; the
   widgets return when you leave full screen, and the tray icon stays as it
   was.
5. **More widgets than fit.** Connect more devices than the free space
   holds (or narrow the space with other programs' items). The widgets that
   fit show in sidebar order; the tray icon appears and its tooltip lists the
   rest.
6. **Exit while hidden.** Close the window (it keeps running), then choose
   Exit from the tray menu. The process ends and no ghost tray icon stays
   (hover the area to check).
7. **Second launch while hidden.** Close the window, then start OmniGear
   again. The hidden window comes to the front; no second process stays.
8. **Low battery.** With the tray icon hidden (not pinned), let a device drop
   to 20 % or less, or reconnect one that is low. One notification appears,
   and not again on every reconnect while the level stays low.
9. **Mixed DPI.** With two monitors at different scaling, the tray icon's size
   follows the taskbar it is on.
10. **Widget click.** Click a real widget: the OmniGear window comes to the
    front, on that device's page. Click again: the window hides. Another click
    shows it again.
11. **Tooltip with the widget off.** Turn off "Show battery on the taskbar" for
    a device. The tray icon shows and its tooltip text lists that device's
    level.
12. **Widget tooltip.** Rest the mouse on a widget. A tooltip shows the
    device's name and level (e.g. "Mouse 87%") and follows the level when it
    changes.
13. **Notification click.** Click the low-battery notification (check 8). The
    OmniGear window comes to the front.

14. **Start with Windows.** Install a release build, then sign out and in. No
    window opens; the widgets (or the tray icon) appear and the mouse has its
    saved settings. Task Manager, Startup apps, lists OmniGear. Turn off "Start
    with Windows" in Settings: the entry disappears; turn it on: it returns.
    After an update the entry still works. Uninstalling removes it. A build
    started with `cargo run` never adds an entry.

## Results

Run on 2026-12-20 and 2026-12-21. "Sandbox" is a clean Windows 11 in Windows
Sandbox with a simulated mouse and real pointer input; "owner" is the owner's
desktop with a real mouse. "Not yet run" marks what is left.

| Check | Result |
| ----- | ------ |
| 1 Scaling | owner: OK |
| 2 Explorer restart | sandbox: OK, the widget comes back |
| 3 Auto-hide | owner: OK, slides smoothly with the taskbar; sandbox: OK (no slide animation there) |
| 4 Full-screen app | owner: OK; sandbox: OK, nothing over a full-screen window |
| 5 More widgets than fit | sandbox: OK, 4 of 7 shown and the tray icon appears; the tooltip list is only unit-tested |
| 6 Exit while hidden | owner: OK |
| 7 Second launch | owner: OK |
| 8 Low battery | owner's desktop, simulated mouse: OK, the notification shows with the tray icon hidden; once per drop is unit-tested |
| 9 Mixed DPI | not yet run |
| 10 Widget click | owner: OK (opens the window); sandbox: OK (hides and shows it in turn) |
| 11 Tooltip, widget off | owner: OK |
| 12 Widget tooltip | owner: OK; sandbox: OK in the current Windows style |
| 13 Notification click | not yet run; maps to the tray icon's click (unit test) |
| 14 Start with Windows | not yet run; see also #21 |
