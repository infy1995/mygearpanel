# Supported devices

> For: users who want to know what works, and contributors adding a model. Contains: the tested devices and what is untested.

## Tested

These models were used with MyGearPanel on real hardware. Each vendor table is
made from the list of models in the app itself.

<!-- Each vendor table is generated from `MODELS` in its driver crate; a test fails when the
two differ. After changing a vendor's `MODELS`, regenerate its table with
(PowerShell)
`$env:MYGEARPANEL_BLESS=1; cargo test -p mygearpanel-<vendor> --test devices_doc; Remove-Item Env:MYGEARPANEL_BLESS`
and commit the file. -->

The drawing of a keyboard shows the keys that Windows gets: a key with other work shows
that work, and with two keyboards a press on one also shows on the page of the other.

The tab "Keys" of every keyboard with a drawing has a test of its keys. It shows which keys were
pressed, and which typed twice: pressed again almost at once after they came up. The
profile key, the lock, the wheel, Fn and the keys G1 to G6 of the K100, and its keys with other work,
can be tested while MyGearPanel controls it: whether their signal comes, not whether they
type twice. Until the test ends they do nothing else. The wheel has to be turned both ways and
pressed. The volume roller of the K100 and of the Apex Pro has to be turned both ways, also
while MyGearPanel does not control the keyboard; whether it can be pressed is not checked, and the
volume changes meanwhile. A wheel or a roller that turns back and forth within a single turn is
named, with how often it did. That of the Apex Pro was never tried here: what its roller and
its media key send is not confirmed.
On the Onionite a key that was given another single key counts by that key; one with a shortcut, a
macro, nothing, or the work of another key is named and can be tested once it is back at
"Default". The keys that such a shortcut presses count as tested with it. Fn of
the other keyboards cannot be tested, and the Windows key gives no answer while it is locked. Keys of another keyboard count too. Nothing is saved, and nothing is
sent to the keyboard for the test.

The tab "Device" of every device ends with how it is connected. With it stands the firmware
version, if the device tells one: the PRO X SUPERLIGHT 2 (and its receiver, while the mouse uses
that), the K100 RGB, the Apex Pro, the Stealth Pro II (and the transmitter that it answers
through), and the ALU104 Onionite on its receiver and on the cable. It is read when the page of
the device is opened, and never changed. For the Arctis Nova 7 Wireless no version is shown.
The Onionite tells none on Bluetooth: the page keeps the one that was read on the receiver or the
cable since MyGearPanel was started.

### Logitech

<!-- devices:logitech:start -->
| Model | Kind | Connections | Settings |
| ----- | ---- | ----------- | -------- |
| PRO X SUPERLIGHT 2 | mouse | wireless through a receiver (wireless PID `0x40A9`); cable (USB `046D:C09B`) | DPI (X and Y), polling rate, lift-off distance, surface mode, switch mode (LIGHTFORCE), single scroll step filter (BHOP), battery |
<!-- devices:logitech:end -->

MyGearPanel keeps up to five DPI levels of a mouse, each with X and Y of its own if you want. They are saved on
this computer, not in the mouse, which only gets the DPI of the level you choose.

Change these settings in the app, or with the `mygearpanel-cli` command
([CLI.md](CLI.md)). The protocol behind them:
[protocols/logitech.md](protocols/logitech.md).

The mouse stores the surface mode and the switch mode itself. What you set for the other
settings is not written into the mouse: MyGearPanel saves it and sends it again every time the
mouse connects, so keep it running. The first time, it takes the sensitivity, the lift-off distance,
the polling rate of the wireless connection and the scroll step filter over from the memory of
the mouse. Buttons that you assigned there work as from the factory while MyGearPanel controls
the mouse; the assignments stay in its memory.

On the tab "Device", "Settings source" lets you choose "Mouse memory" instead. The mouse then
uses the settings and the buttons stored in it, also while MyGearPanel runs. MyGearPanel sends it
no setting and writes nothing to its memory; it shows the values that the mouse tells, without a
way to change them. Your values in MyGearPanel stay saved, and are sent again when you choose
"MyGearPanel".

### SteelSeries

<!-- devices:steelseries:start -->
| Model | Kind | Connections | Settings |
| ----- | ---- | ----------- | -------- |
| Apex Pro | keyboard | cable (USB `1038:1610`) | RGB lighting (per-key, effects, profiles, static), brightness, OLED live stats (128x40) |
| Arctis Nova 7 Wireless | headset | USB transmitter (USB `1038:22A1`) | volume limiter, microphone, equalizers, auto shut-off, mute light, Bluetooth, battery |
<!-- devices:steelseries:end -->

Change keyboard lighting and brightness in the app or with the
`mygearpanel-cli` command ([CLI.md](CLI.md)); OLED live stats and headset
settings are changed in the app. The Arctis Nova 7 Wireless stores its settings
itself, so MyGearPanel reads them. Before it changes one for the first time, it saves both
equalizers of the headset in `%APPDATA%\MyGearPanel\backups\headset-1038-22a1.bak`. A
preset overwrites the equalizer in the headset, so MyGearPanel saves your own curve in
`settings.ini` when you choose one. "Custom" brings the saved curve back. A preset whose
bands you move does not replace it until you click "Save as Custom" below the bands. An own
curve that equals a preset counts as that preset. The protocol behind them:
[protocols/steelseries.md](protocols/steelseries.md).

The tab "Lighting" shows the US keyboard in the chosen color and brightness, the tab
"Display" what MyGearPanel drew last on the small screen. Each value on the small screen
is shown with a small icon (clock, battery or device kind, CPU chip, RAM stick,
graphics card). CPU and NVIDIA GPU slots show both load and temperature side by side when
both are available. Windows knows the CPU temperature only when the firmware reports a
thermal zone named after the CPU, which many desktop computers do not; CPU then shows
the load alone. When Battery is enabled on the display, each
connected battery device is shown with its device icon (mouse, headset or keyboard,
numbered if more than one shares a kind), cycling every few seconds when two or more are
connected; the battery icon means that none reports a level. Besides the clock, battery
and system load, the display can show the active track ("Show currently playing track")
from Windows media controls — title, artist and a play/pause sign while media is playing
or paused (a long title or artist scrolls through once when the track starts and then
rests), falling back to the other selected values when nothing is active; track names
stay in memory and are never logged. MyGearPanel controls the lights of the keyboard from
the start: per-key colors, up to five profiles kept by MyGearPanel,
and twelve lighting effects (including "Music", which follows the computer's audio output
with no microphone); the four effects that react to key presses are omitted because this
HID interface does not report typed keys. On the tab "Device", "Settings source" lets you
choose "Keyboard memory" instead: then you keep its onboard lighting ("From memory"; the
keyboard does not report these colors, so the drawing is not lit) or pick one static color
for the whole keyboard. Switching deletes no profiles. While SteelSeries GG runs and you
never chose, MyGearPanel waits until you close it. A color that you saved before the control
was on by default becomes the color of the first profile. When the computer sleeps or MyGearPanel closes, the keyboard's onboard
lighting returns.

### Turtle Beach

<!-- devices:turtle-beach:start -->
| Model | Kind | Connections | Settings |
| ----- | ---- | ----------- | -------- |
| Stealth Pro II | headset | USB transmitter (USB `10F5:2287`, `10F5:2288`) | microphone, noise gate, noise cancellation, Superhuman Hearing, equalizers, wheel, button, auto shut-off, charging hub lights, battery, spare battery |
<!-- devices:turtle-beach:end -->

The charging hub (`2287`) and the small USB transmitter (`2288`) both work, and your saved
curves, the battery history and the backup are the same with either. The headset
answers only the transmitter that it connected to first after you switched it on, so with one
in a computer and one in a laptop, only one of them can change its settings. The other shows
the headset as not connected. To change that, switch the headset off, and on again while the
other computer is off or its transmitter is unplugged. With two transmitters in one computer
MyGearPanel uses the one it finds first, so plug in only one. The lights of the hub can be changed
only while the headset is connected through it.

The tab "Battery" shows the charge of the spare battery in the hub.

The Stealth Pro II stores its settings itself, so MyGearPanel reads them. Before it changes
one for the first time, it saves them in
`%APPDATA%\MyGearPanel\backups\headset-10f5-2287.bak`. The group "Backup of the settings" on
the tab "Device" compares them with the headset and puts back what differs. Afterwards it
reads the headset again to check that everything was kept. The microphone level, which
follows Windows, and the presets that you saved in the headset are not in the backup. If your
own equalizer curve was in use then, it takes the place of the one that "Custom" would bring
back. If the headset is not connected through the charging hub, the lights of the hub
stay as they are, and a backup made then does not hold them. If you used MyGearPanel before
it made backups, yours holds the settings from the first change after that update. A change made right
before you close MyGearPanel is dropped if there is no backup yet.

The protocol behind the headset:
[protocols/turtle-beach.md](protocols/turtle-beach.md).

Only your own curve of an equalizer goes into `settings.ini` when you choose a preset,
which overwrites it in the headset. "Custom" brings the saved curve back. A preset whose
bands you move does not replace it until you click "Save as Custom" below the bands.
While Turtle Beach Swarm II runs, MyGearPanel leaves the headset alone: only one
of the two programs can get its answers.

### Corsair

<!-- devices:corsair:start -->
| Model | Kind | Connections | Settings |
| ----- | ---- | ----------- | -------- |
| K100 RGB | keyboard | cable (USB `1B1C:1B7D`) | polling rate, brightness |
<!-- devices:corsair:end -->

The app has a page for it; the `mygearpanel-cli` command ([CLI.md](CLI.md))
changes the polling rate and brightness. The protocol behind it:
[protocols/corsair.md](protocols/corsair.md).

The keyboard stores its settings itself, so MyGearPanel reads them and saves
nothing. While Corsair iCUE runs, MyGearPanel leaves the keyboard alone: only one
of the two programs can control it.

The colors of the lights and other work for keys (another key, a shortcut, a
macro, the sound, the music, the calculator, a button or the wheel of a mouse), each picked on a drawing of the US keyboard, the
function of the wheel, the G keys (as the keys F13 to F18 until you change them)
and the lock of Windows shortcuts work while MyGearPanel controls the keyboard. A key that is a mouse
button holds it until you let go of the key, so you can drag with it. "Left" and "Right" are the buttons
on that side of a mouse, also where they are swapped in Windows: "Left" then opens a menu. "Double click"
always double-clicks the button that opens things, and does nothing while a key holds that button. The wheel turns one step for each press. On
an ISO keyboard the two extra keys cannot be picked, and Fn cannot be changed.
MyGearPanel controls the keyboard from the first start, unless you switched that off in an
earlier version. So its lights change then: they show the colors of MyGearPanel, no longer those
of the profile stored in the keyboard, which stays there. To go back, choose "Keyboard memory" under "Settings source" on the tab
"Device": the keyboard then uses its own lights, profiles and macros on the G keys, and
MyGearPanel remembers the choice. Brightness and polling rate work either way. A lock of
shortcuts that you turned on at the keyboard turns off when MyGearPanel takes the control
or gives it back. While it controls the keyboard,
MyGearPanel receives every key press from it; it does not store,
log or send them. The exception is a macro that you record: its keys are saved as text
in `%APPDATA%\MyGearPanel\app.ini`, so do not record passwords. A macro
plays once, 2 to 255 times, over and over while its key is held or until it is pressed
again, or it holds its keys down until then, for example to run in a game. The page shows it on a
time line and can replay it there without pressing a key. It plays with the pauses you
recorded or with a fixed one, and a single key press can be made shorter or longer, get
another pause after it, or be removed. Some online games forbid several actions from one
key press, so check the rules of the game. The profiles and
macros stored in the keyboard rest meanwhile. MyGearPanel keeps up to five
profiles of its own, each with its colors, effect, keys, macros, wheel function and
shortcuts to lock. You choose one on the page or go to the next one with the
profile button, and that function can be given to any other key that can be
changed. The colors can stay as they are, breathe, or give way to a gradient, a
color cycle, an aurora, a wave, a spiral or a fire. Rain, a sweeping line or
twinkling keys can go over them, and pressed keys can glow, send out a ring or
throw sparks. For these three MyGearPanel remembers a pressed key until its light
cannot change a picture any more, for about 5 seconds at most. A heat map shows
which keys you press often: for it MyGearPanel remembers how warm each key is, until
it is cold again after about a minute, also when you go to another profile with a heat
map. All of this stays in memory while the effect is on; it is never saved or logged.
On a locked desktop the lights go on, but every key does its usual work, so that you
can type your password: changed keys, the G keys and macros rest, and no light follows
what you type. While the computer sleeps the keyboard shows its own lights.
"Music" shows bars over the keys that follow the sound the computer plays, low tones on
the left and high ones on the right, in two colors or as a rainbow; the keys around them
have your own colors, dimmed. MyGearPanel listens to the output of the computer for it,
never to a microphone, and only while it controls the keyboard with this effect and the
desktop is unlocked. Nothing of the sound is saved, logged or sent. Without sound the
bars rest. While a program uses the output for itself alone they rest too, because
Windows gives nobody else its sound. No key goes clearly from dark to bright more than
three times in a second, so with quick beats some of them are left out. The edge, the
logo and the ring of the wheel keep their own colors, do what the keys do, or have a
rainbow that runs around the keyboard whatever the keys do. Two indicators can lie over
all that: the Caps Lock key is white while capital letters are on (off until you
switch it on), and the padlock is red while the shortcuts are locked (on until you
switch it off). MyGearPanel asks Windows for the state of Caps Lock when it takes
control and when you used the key on this keyboard, so it notices a change made by
anything else, such as another keyboard or program, only the next time. Among white
keys the white Caps Lock key does not stand out. The drawing
on the tab "Lighting" shows the colors and the chosen effect as they move, and an
indicator lit only while it is lit on the keyboard. For the
effects that follow the keys it shows sample keys until you press one while the
window of MyGearPanel is active, and then the same lights as the keyboard. It
does the same with "Music": an example until something plays. It
never shows what you type in other windows, also not when you come back while
those keys can still change the lights: the drawing waits for up to about 5 seconds,
with a heat map about a minute. What it showed is dropped as soon as you leave the
window or the page.

### Dark Project

<!-- devices:sonix:start -->
| Model | Kind | Connections | Settings |
| ----- | ---- | ----------- | -------- |
| ALU104 Onionite | keyboard | wireless through its receiver (USB `0C45:FEFE`); cable (USB `0C45:80CC`); Bluetooth (battery only) | battery, light, sleep time, debounce, key pairs |
<!-- devices:sonix:end -->

These can be changed: the light, the pairs of keys, the debounce level and the time after which
the keyboard sleeps. The battery is shown. The keyboard runs its 19 light effects itself, also
without MyGearPanel, and the tab "Lighting" chooses the effect, its speed, direction and color,
and the brightness. It also gives each key a color of its own, which the keyboard stores beside
the effect. The `mygearpanel-cli` command ([CLI.md](CLI.md)) can only read the light, the
sleep time, the debounce level and the battery, not the colors or the pairs of the keys. The
protocol behind it:
[protocols/sonix.md](protocols/sonix.md).

It works on its 2.4 GHz receiver and on the cable, with the switch on the keyboard in the
matching place. On Bluetooth the keyboard only tells its battery level: MyGearPanel shows
that and whether the keyboard is asleep, but its settings can be neither read nor changed
there. The page shows the ones that were read on the receiver or the cable since MyGearPanel
was started, else none. That the keyboard sleeps on Bluetooth is seen up to 45 seconds later
while its page is open, and up to 90 seconds later while the window is hidden. For the first
15 seconds after it connects its level is not shown, because it jumps then. It does not tell
on Bluetooth whether it charges, so the page never says that it does; the chart marks a rise
by 3 points or more as a charge. The
`mygearpanel-cli` command does not list it on Bluetooth.

The tab "Lighting" has two views. "Colors" shows the stored colors of the keys, "Effect" the
effects. Going from one to the other changes nothing on the keyboard: it shows its colors when
you choose one or click "Turn on", and an effect when you choose that. The colors stay stored
while an effect runs.

The tab "Snap Tap" has pairs of keys; others call this SOCD. While both keys of a
pair are held, only the one pressed last works, always the same one, or neither. The page
shows one pair: two big keys and a ball that rolls to the one that works while you hold them.
Choosing plays an example, and the choice is stored in the keyboard. For another pair click
"New pair" and then two keys on the drawing. It has room for 40 pairs,
and a key can be in one. Fn, the four keys above the number pad and a key that does something
else cannot be paired. Fn+S, unless you change it, switches all pairs off and on. The keyboard tells
that only at that moment and cannot be asked, so the page shows what it told last ("On", "Off"), and
"Not known yet" until the first time. MyGearPanel remembers it, also after a restart and on another
connection. It is wrong when you switched them while MyGearPanel was closed or on another computer,
until you press Fn+S again. Two keyboards of this model on one computer share what is remembered.
If both keys of a pair arrive while you hold them on this page, a line says that it seems to be off.
Some games and tournaments forbid such pairs. The pairs are read when the tab is opened.

The debounce level stands last on the tab "Keys": a worn switch can report one press twice, and
a higher level is meant to filter that. What the five levels do exactly is not known, and on
quick taps no difference between them could be measured.

The tab "Keys" changes what a key does, by itself ("Without Fn") and while Fn is held ("With Fn"):
another key or a shortcut with the left Ctrl, Shift, Alt and Windows keys, a media key, a button
or the wheel of a mouse, a function of the keyboard (brighter, next effect, lights off, battery,
Bluetooth 1 to 3, Windows lock, Snap Tap on or off), a macro, or nothing. The keyboard stores it, so it works
without MyGearPanel too. With Fn, the drawing shows all shortcuts with a list below it ("All
shortcuts" goes back to it from a picked key), and
"Default" brings a shortcut of the factory back. What cannot be changed: Fn, F1 to F12 with Fn,
and without Fn a key of a pair until you separate it. "Connect again", the Mac lock and the page
of the maker are shown and come back as the default of their own key, but cannot be put on others.
**Fn+Del resets the keyboard to its factory settings.** The page warns about it and can turn it
off. It cannot turn it on again. Work that MyGearPanel does not know is shown as "Something set in
another program", and a macro of another program as such; neither is ever replaced without a warning.

A macro can be on any key that can be changed, by itself and with Fn. It is recorded and corrected
on the page like that of the keyboard above, plays once, several times, until the key is pressed
again, or holds its keys down until then, and has the recorded pauses or the same one everywhere. It
stays a draft until you click "Save in the keyboard", which takes a few seconds; no other key can be
changed meanwhile. When the key gets other work, its macro becomes a draft again. The drafts are
gone when you exit MyGearPanel. The keyboard plays the macro itself, also without MyGearPanel and on
another computer.

- There is room for 512 bytes in all macros together, about 60 key presses; a bar shows how much is taken.
- A macro that plays stops when you open a page of this keyboard in MyGearPanel. One that repeats
  starts over after about 12 ms, whatever its pauses are.
- The Windows key, Alt+Tab and Ctrl+Alt+Del cannot be recorded, and neither can media keys.
  **Do not record passwords:** the macro is kept as text in `%APPDATA%\MyGearPanel\macros` and can be
  read from the keyboard.
- Some online games forbid several actions from one key press.
- Saving takes 4 to 6 seconds on the receiver and about one second over the cable.
- Macros of another program cannot be shown or kept: MyGearPanel does not read them. To
  store your own, remove them all first; the page asks before that, and no backup has them.
- If saving breaks off, because the keyboard fell asleep or was unplugged, the page says so and
  offers to finish it or to remove all macros. Until then a key can do nothing or press something
  wrong, and no other key can be changed.
- A key can play a macro that is not in the keyboard any more, for instance after another program
  removed it. It then plays all stored macros. The page marks such a key and says what repairs it.

Every change of the light makes the keyboard blink once. It tells a color that was chosen with
Fn, but not one that a program has set, so MyGearPanel remembers the last one. While the light has
one color that MyGearPanel does not know, the page asks for a color before anything else of the
light can be changed. A color that another program or computer has set is not noticed: the page
shows the old one until you choose a color. Nor does the keyboard tell that the light was switched
off with Fn+Print Screen. If the color of the effect is not known when the
key colors are turned on, that color is lost. The colors of single keys are read from the
keyboard. A change of the light with Fn shows within about 5 seconds, but only for 30 seconds after
you came to the page or after the last change; later it shows when the page is opened again, the
window is shown or the session is unlocked. A change on an open page before that may put the
old light back, but keeps a color that was chosen with Fn.

Only the white one (`WH` in the name of its receiver) was tested; other colors are found by
the form of that name and must report the same product ID.

While the keyboard sleeps it answers nothing. Its page then shows what it said last, and
the light and the sleep time can be changed again after any key was pressed.

The keyboard does not report its battery level, so MyGearPanel reads it when the keyboard
connects or wakes up, when the window is shown or the session unlocked, and in between once a
minute while it is awake, on the receiver and on the cable (every 20 seconds while the window is
shown or, on the receiver, the taskbar shows it, every 5 seconds while its page is open). It does not report either that it charges, so
that shows after the same time. The reads also tell that it fell asleep when it does not report
it: on the receiver after about 25 seconds if the taskbar shows it, or 10 seconds with its page
open. While it sleeps there, one short request every 10 seconds finds out that it woke up when
it does not report that, as long as somebody uses the computer. Asking does
not keep it awake. In our one test on the cable the keyboard did not fall asleep.

The keyboard stores its settings itself, so MyGearPanel reads them. It saves only the light that
it has set last, for what the keyboard does not tell, and never sends it on its own. Before the
first change it saves once what the keyboard had stored, except for the color of the light and
the macros, in `%APPDATA%\MyGearPanel\backups\keyboard-0c45-80cc.bak`.
There is one such file per model, so a second keyboard of the same model gets none. The copy of
the macros is also one per model: once you store or remove a macro in one of two such keyboards,
MyGearPanel takes those in the other for macros of another program.
The group "Backup of the settings" on the tab "Device" compares it with the keyboard and
puts back what differs: the keys, the shortcuts with Fn, the key colors, the sleep time, the
debounce level and the light. A key that plays a macro now keeps it, and one that played a
macro then works as usual, because the backup does not hold macros. The shortcut for the
factory reset is never put back. The backup has the color of the light
only if it was chosen with Fn. Without it the light gets the color that was chosen last, and is left
out if none is known. A light that was off is only switched off. A light
with an effect, a sleep time or a debounce level that MyGearPanel does not know is left out too.
The group says each of these. If a restore breaks off, "Try again" goes on
with what is missing.

## Untested

Any other Logitech mouse that speaks HID++ 2.0 and has the features
"Extended adjustable DPI" (`0x2202`) and "Extended adjustable report rate"
(`0x8061`) should work. MyGearPanel finds it, reads its limits from the mouse
itself and lists it as an untested "Logitech HID++ mouse" with the name the
mouse gives. Nobody has tried one yet, so expect surprises.

Older Logitech mice that have the earlier DPI and report rate features
(`0x2201` and `0x8060`) do not work yet: the driver does not know those
features.

Other SteelSeries keyboards, also other Apex models such as the TKL or Gen 3,
are not supported yet: MyGearPanel does not list them.

Other headsets are not supported yet. To add a device, see
[ADDING_A_DEVICE.md](ADDING_A_DEVICE.md).
