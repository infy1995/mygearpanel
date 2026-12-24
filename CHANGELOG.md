# Changelog

All notable changes to MyGearPanel, newest first. Generated from commits with
[git-cliff](https://git-cliff.org), then edited by hand before each release
(see [docs/RELEASING.md](docs/RELEASING.md)).

## [Unreleased]

## [0.1.0-rc.2] - 2026-12-22

A second test version, for trying out the update from 0.1.0-rc.1. The installer
file is now called `OmniGear-Setup.exe`. The log moved to `%APPDATA%\OmniGear`,
out of the install folder, where it made the installer say that OmniGear is
already installed; the old `omnigear.log` and `omnigear.old.log` in
`%LOCALAPPDATA%\OmniGear` are no longer used and can be deleted. The log no
longer records mouse clicks, and it now says when a mouse lacks a feature
OmniGear needs.

## [0.1.0-rc.1] - 2026-12-22

A test version before 0.1.0, for trying out how OmniGear installs and updates.
It changes the sensitivity, polling rate and lift-off distance of the Logitech
PRO X SUPERLIGHT 2 mouse and shows its battery level on the taskbar or in the
tray. On the SteelSeries Apex Pro keyboard it can show live stats on the OLED
display.
