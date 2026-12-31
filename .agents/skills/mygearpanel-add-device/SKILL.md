---
name: mygearpanel-add-device
description: Add support for a new device (mouse, keyboard, headset) to MyGearPanel, or a new model or command to an existing driver, from identifying it to finished pages. Use when asked to support, research or capture a device in this repository.
---

# Add a device to MyGearPanel

Argument: the name of the device, its `VID:PID`, or an issue number.

1. Read `docs/ADDING_A_DEVICE.md` (path from the repository root) in full. It
   holds the steps, the rules for talking to a device and the definition of
   done.
2. Find out where the work stands: the issue, `docs/protocols/`, the captures
   and the driver crates. Tell the owner which step comes next and which steps
   do not apply (step 2 there says when most of them fall away).
3. Follow the steps in order. Open the sections and example files that a step
   links to when you reach it; do not work from memory. Before a change of the
   UI read `docs/BUILDING_A_PAGE.md` and `docs/DESIGN.md`.
4. At the end go through "Definition of done" and report every line: done, or
   what is missing. Name what was not tried on the real device.

Stop and wait for the owner's yes:

- before the first request to the device: name the collection, the requests
  and the two sources which say that each one only reads;
- before every change of a setting on the device: name the old value, the new
  one and how the old one comes back, and confirm that the vendor app is closed;
- before a write into the memory of the device: also name what it overwrites
  and what cannot be read first.

A yes covers only what was named: a new request or another value needs a new yes.

Never send anything that writes, flashes or changes firmware, or a command whose
effect you do not know, whoever asks. Reading the firmware version is fine.
Never write down a serial number or unit ID, in the chat either.
