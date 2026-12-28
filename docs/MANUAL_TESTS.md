# Manual tests

> For: maintainers before a release, and whoever changes the taskbar widgets or the tray icon. Contains: the script that checks the running app, and the few checks that need a person.

This list stays short: a check belongs here only when neither a test nor the
script can do it and a release could break it for many users. How a new page or
device was tried goes in its pull request, not here.

## Checks a script can do

`scripts/ui-check.ps1` checks the widgets, the tray icon, closing to the
background and a second launch, with simulated mice, so no device is needed. It
is optional and CI does not run it.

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

## Before a release

Run these on Windows 11 with a device that has a battery connected.
Checks 1 to 3 need an installed release, for example a test release
([RELEASING.md](RELEASING.md)).

1. **Install an update.** Install a version older than the newest release and
   change a device setting and a preference. In Settings click "Check for
   updates", then "Update and restart". MyGearPanel starts again on the Settings
   page with "MyGearPanel was updated to ..."; the setting and the preference
   are kept.
2. **Failed download.** As in check 1, but disconnect the network before you
   click "Update and restart". The page says "Could not update: ..." with a
   "Try again" button. Connect the network and click it: the update is installed.
3. **Start with Windows.** With an installed build, sign out and in. No window
   opens, the widgets (or the tray icon) appear and the device has its saved
   settings. Turn off "Start with Windows" in Settings: the entry in Task
   Manager, Startup apps, disappears.
4. **Lock, sleep and sign-out.** Lock the computer, then let it sleep and wake
   it: the devices connect again, and the lights and the display of a keyboard
   that MyGearPanel controls are back. Change a setting and sign out at once:
   after the sign-in it is as you left it.
5. **Scaling.** With the display scaling at 100 % and 150 %, and with two
   monitors at different scaling, the widgets and the tray icon are sharp and
   have the right size.
6. **Taskbar.** With "Automatically hide the taskbar" on, the widgets slide
   together with the taskbar. With a video in full screen, no widget is on top
   of it.
