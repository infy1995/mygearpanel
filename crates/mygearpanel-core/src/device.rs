//! Device description and the [`Device`] trait every driver implements.

use std::time::Duration;

use crate::{
    Backup, BackupContents, Battery, Capabilities, ComputerControl, DeviceParts, Equalizer, Error,
    FirmwareVersion, InputEvent, KeyChange, KeyColors, KeyLayer, KeyPair, KeyPairs, KeyTable,
    KeyTableChanges, KeyboardLayout, MacroSlot, MacroWriteError, PartId, Result, Setting,
    SettingKind, SpareBattery, StoredKeys, StoredMacros, WaitHandle,
};

/// What sort of peripheral a device is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeviceKind {
    /// A mouse.
    Mouse,
    /// A keyboard.
    Keyboard,
    /// A headset.
    Headset,
}

impl DeviceKind {
    /// Returns the kind as one lower case word, for the names of files.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Mouse => "mouse",
            Self::Keyboard => "keyboard",
            Self::Headset => "headset",
        }
    }
}

/// Static information that identifies a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// USB vendor ID, e.g. `0x046d` for Logitech.
    pub vendor_id: u16,
    /// USB product ID.
    pub product_id: u16,
    /// Human readable name, e.g. "PRO X SUPERLIGHT 2".
    pub name: String,
    /// What sort of peripheral this is.
    pub kind: DeviceKind,
}

/// How a device is connected to the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Connection {
    /// Through a radio receiver.
    Wireless,
    /// Over Bluetooth, without a receiver of its own.
    Bluetooth,
    /// Through a cable.
    Wired,
}

/// Something a device reports on its own, without being asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceEvent {
    /// The device came online (woke up or came into range).
    Connected,
    /// The device went offline (asleep or out of range).
    Disconnected,
    /// The battery state changed.
    Battery(Battery),
    /// The battery state changed, but the device does not tell the charge.
    BatteryUnknown,
    /// A setting changed on the device itself (for example the microphone
    /// mute button on a headset).
    SettingChanged(Setting),
    /// All [pairs of keys](KeyPairs) were switched on (`true`) or off on the
    /// device itself. While they are off, their keys type as usual, although the
    /// pairs stay stored.
    PairsSwitched(bool),
    /// The user pressed a button or turned the wheel of a device the computer
    /// controls ([`Device::computer_control`]).
    Input(InputEvent),
    /// The device answered after all, late or to another program, though it had
    /// missed a request: it is awake. That is told once, not for every answer.
    Heard,
    /// The device answered a request that this program did not send, so
    /// another program talks to it.
    OtherProgram,
}

/// How often a device is asked for its battery, by what the user sees of the app
/// ([`Device::ask_schedule`]). The limits are in CONTRIBUTING.md, "Stay light".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AskSchedule {
    /// While the window is hidden.
    pub hidden: Duration,
    /// While the window is shown: its bar tells whether the device is there.
    pub window: Duration,
    /// While the page of the device is shown.
    pub page: Duration,
}

impl AskSchedule {
    /// The times for a device that never reports on its own and is not kept
    /// awake by the questions. One that is off holds up the changes of the others
    /// for a quarter of a second each time, so its page asks not more often.
    pub const DEFAULT: Self = Self {
        hidden: Duration::from_mins(5),
        window: Duration::from_mins(1),
        page: Duration::from_secs(3),
    };
}

/// The settings that a device uses on its own, from its memory ([`Device::own_settings`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnSettings {
    /// The settings. One with a value per connection comes with the connection.
    pub settings: Vec<(Setting, Option<Connection>)>,
    /// Whether buttons do something else than from the factory, which is not among the
    /// settings.
    pub left_out_buttons: bool,
}

/// How a change in a table that a keyboard stores ended, when the keyboard answered:
/// one of its [pairs of keys](KeyPairs) or [what a key does](StoredKeys).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[must_use]
pub enum TableOutcome {
    /// The keyboard holds what was asked for.
    Stored,
    /// The change is not stored, because the keys are not any more what they were when
    /// they were read: another program or computer has changed them, or there is no
    /// room for one more pair. Nothing was written, except for a pair whose first write
    /// broke off before the keys were read again: that one may have left
    /// [half of it](KeyPairs::halves). The caller reads them again.
    ChangedMeanwhile,
}

/// A driver for one connected device.
///
/// A driver translates high level [`Setting`]s into the vendor's byte
/// protocol and sends them through a [`Transport`](crate::Transport).
pub trait Device {
    /// Returns the identification of the device this driver controls.
    fn info(&self) -> &DeviceInfo;

    /// Returns the name of the model in a word or two, for where the full one does not
    /// fit, or `None` if the driver does not know it; the kind of the device then stands
    /// for it. The default is `None`.
    fn short_name(&self) -> Option<&'static str> {
        None
    }

    /// Returns what the device has on it that none of its settings tells, for the drawing on
    /// its page. The default is nothing.
    fn parts(&self) -> DeviceParts {
        DeviceParts::default()
    }

    /// Returns the kinds of settings this device can change.
    fn supported_settings(&self) -> &[SettingKind];

    /// Applies one setting to the device.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnsupportedSetting`](crate::Error::UnsupportedSetting)
    /// if the device cannot change this setting, or a transport/protocol error
    /// if talking to the device fails.
    fn apply(&mut self, setting: Setting) -> Result<()>;

    /// Returns how the device is connected.
    fn connection(&self) -> Connection;

    /// Asks the device what it can do.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn capabilities(&mut self) -> Result<Capabilities>;

    /// Reads the current value of one setting from the device, or `None` if
    /// the device supports changing this setting but cannot report its current
    /// value back (write-only hardware).
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnsupportedSetting`](crate::Error::UnsupportedSetting)
    /// if the device does not have this setting, or a transport/protocol error
    /// if talking to the device fails.
    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>>;

    /// Reads the battery, or `None` if the device has none or does not tell its
    /// charge; [`Capabilities::battery`] tells the two apart.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn battery(&mut self) -> Result<Option<Battery>>;

    /// Tells, without asking the device, whether the driver can ask for a version on this
    /// connection, also while the device [is waiting](Self::is_waiting). The list of
    /// [`Self::firmware`] may still be empty or lack
    /// [`FirmwarePart::Device`](crate::FirmwarePart::Device). The default is `false`.
    fn tells_firmware(&self) -> bool {
        false
    }

    /// Reads the versions of the firmware in the device and in its receiver. A part whose
    /// version is not known is missing, and one that [is waiting](Self::is_waiting) is sent
    /// nothing and returns none. The default has none.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn firmware(&mut self) -> Result<Vec<FirmwareVersion>> {
        Ok(Vec::new())
    }

    /// Reads the settings that the device uses on its own, before the computer controls it
    /// for the first time ([`Self::take_control`]). Nothing is changed. There are none if the
    /// computer controls it already or the device cannot tell, which is the default.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn own_settings(&mut self) -> Result<OwnSettings> {
        Ok(OwnSettings::default())
    }

    /// Makes the device take its settings from the computer, before saved
    /// settings are sent: when it is found and after a reconnect.
    ///
    /// Some devices fall back to settings stored in themselves when they
    /// wake up (a Logitech mouse returns to onboard mode). The default does
    /// nothing.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn take_control(&mut self) -> Result<()> {
        Ok(())
    }

    /// Tells whether the device can [go back](Self::release_control) to the settings in its own
    /// memory after [`Self::take_control`], so the user can choose between both. A device with
    /// [`Self::computer_control`] has that choice without it. The default is `false`.
    fn can_release_control(&self) -> bool {
        false
    }

    /// Makes the device take its settings from its own memory again, of which nothing is
    /// changed. One that does so already is only asked. The default does nothing.
    ///
    /// # Errors
    ///
    /// Returns an error if talking to the device fails, or if it still takes its settings from
    /// the computer.
    fn release_control(&mut self) -> Result<()> {
        Ok(())
    }

    /// Takes the diagnostic notes gathered since the last call, oldest
    /// first, for a log: for example the raw bytes of the notifications
    /// the driver uses. They hold no reports of buttons or keys; a DPI
    /// change made with a button may show as a DPI event. The default has
    /// none.
    fn take_notes(&mut self) -> Vec<String> {
        Vec::new()
    }

    /// Waits up to `timeout` for the device to report something on its own.
    /// A zero timeout does not wait, but still collects the reports that
    /// already arrived (the device's [`Device::wait_handles`] said so).
    ///
    /// Returns `None` if nothing happened in that time.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>>;

    /// Returns the handles that become signalled when the device has
    /// something to read, so a caller can sleep until then. A driver
    /// forwards its transport's handles. The default has none: a caller
    /// that sleeps (the app's device worker) then never wakes for the
    /// device's reports, and sees them only when it wakes for something
    /// else.
    fn wait_handles(&self) -> Vec<WaitHandle> {
        Vec::new()
    }

    /// Sends a 1-bit monochrome bitmap to the device's OLED display.
    ///
    /// `pixels` is row-major, MSB-first (`1` = pixel on), of length
    /// [`OledSpec::buffer_len`](crate::OledSpec::buffer_len). The driver
    /// encodes it into the device's wire format.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`](crate::Error::Protocol) if `pixels` has the
    /// wrong length, or a transport error if the device has no OLED display or
    /// sending fails.
    fn write_oled(&mut self, _pixels: &[u8]) -> Result<()> {
        Err(crate::Error::Transport {
            message: "OLED display is not supported by this device".to_owned(),
        })
    }

    /// Clears the device's OLED display.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if the device has no OLED display or
    /// clearing fails.
    fn clear_oled(&mut self) -> Result<()> {
        Err(crate::Error::Transport {
            message: "OLED display is not supported by this device".to_owned(),
        })
    }

    /// Tells whether the device stores its settings itself and may be used
    /// with several computers. The caller then reads them on connect, sends
    /// a value only when the user changes it and saves nothing. The default
    /// is `false`.
    fn keeps_settings(&self) -> bool {
        false
    }

    /// Tells whether the device stores the setting `kind` itself. The caller then
    /// reads it on connect, sends it only when the user changes it and saves nothing.
    /// The default is the answer of [`keeps_settings`](Self::keeps_settings) for
    /// every setting. `Dpi` and `DpiXy` are one value, so both need the same answer.
    fn keeps_setting(&self, _kind: SettingKind) -> bool {
        self.keeps_settings()
    }

    /// Tells whether the device answers only the computer that it connected to first
    /// after it was switched on, though it can be used with several. To the others it
    /// seems to be switched off. The default is `false`.
    fn answers_one_computer(&self) -> bool {
        false
    }

    /// Tells whether settings can be changed on the connection it has now. If not,
    /// the caller sends none, and [`Self::read`] fails with
    /// [`Error::Protocol`](crate::Error::Protocol): what was read on another
    /// connection still holds. The default is `true`.
    fn takes_settings(&self) -> bool {
        true
    }

    /// Tells whether changes sent to the device have not been saved in its
    /// own memory yet and wait for [`Self::save_changes`]. The default is
    /// `false`: every change is already saved or lives only while the device
    /// runs.
    fn has_unsaved_changes(&self) -> bool {
        false
    }

    /// Writes pending changes to the device's own memory, if any wait
    /// ([`Self::has_unsaved_changes`]). The default does nothing.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn save_changes(&mut self) -> Result<()> {
        Ok(())
    }

    /// Reads what the device has stored in the blocks that this driver knows how
    /// to write, as text for a file ([`backup_text`](crate::backup_text)). What
    /// the device does not give back, or the driver does not read, is missing;
    /// the protocol notes name it. The caller saves the text before the first
    /// change, and asks only a device that
    /// [keeps its settings](Self::keeps_settings). It holds nothing that tells
    /// one unit from another, such as a serial number. The default is `None`:
    /// there is nothing to save.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails. A part
    /// of the contents is never returned.
    fn backup(&mut self) -> Result<Option<String>> {
        Ok(None)
    }

    /// Asks the device for the curve that `equalizer` uses now, as text for
    /// [`Self::set_custom_curve`], if a preset would overwrite it for good: it is
    /// none of the presets, and the device does not keep it anywhere else. The
    /// default is `None`.
    ///
    /// # Errors
    ///
    /// Returns a transport/protocol error if talking to the device fails.
    fn custom_curve(&mut self, _equalizer: Equalizer) -> Result<Option<String>> {
        Ok(None)
    }

    /// Makes `equalizer` use `curve`, a text that [`Self::custom_curve`] returned
    /// for a device of the same model. By default it is not supported.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidValue`](crate::Error::InvalidValue) if `curve` is
    /// not such a text, and nothing is sent then. Returns a transport/protocol
    /// error if talking to the device fails.
    fn set_custom_curve(&mut self, equalizer: Equalizer, _curve: &str) -> Result<()> {
        Err(Error::UnsupportedSetting(equalizer.preset_kind()))
    }

    /// Tells, without asking the device, whether [`Self::backup`] has something
    /// to save. The caller uses it when there is no time to read a backup. The
    /// default is `false`.
    fn has_backup(&self) -> bool {
        false
    }

    /// Tells whether what a backup holds can be put back: with [`Self::decode_backup`], and
    /// for the keys [`Self::restore_keys`]. The default is `false`.
    fn can_restore(&self) -> bool {
        false
    }

    /// Returns what `backup`, a text of [`Self::backup`], holds, without asking the device.
    /// A value that the driver does not know is only named (`BackupContents::unknown`).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`] if it is not such a text, or if the device
    /// [cannot restore](Self::can_restore) one, which is the default.
    fn decode_backup(&self, _backup: &Backup) -> Result<BackupContents> {
        Err(no_restore())
    }

    /// Reads what the keys do on `layer` and returns what [`Self::restore_keys`] would
    /// change now.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`] if `table` is not one of this device, or if the device
    /// cannot restore one, which is the default. Returns a transport/protocol error if
    /// talking to it fails.
    fn compare_keys(&mut self, _layer: KeyLayer, _table: &KeyTable) -> Result<KeyTableChanges> {
        Err(no_restore())
    }

    /// Makes the keys do on `layer` what they do in `table`, but for those that play a
    /// macro now, and never with the factory reset ([`KeyTableChanges`]). The keys are read
    /// again first. They are written also if nothing would change: a write that broke off
    /// can look finished.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::compare_keys`]. If talking to the device fails, it
    /// may have taken a part.
    fn restore_keys(&mut self, _layer: KeyLayer, _table: &KeyTable) -> Result<()> {
        Err(no_restore())
    }

    /// Returns what a keyboard looks like, for the drawing on its page, or
    /// `None` if that is not known. One with a [`Self::computer_control`] always
    /// has it. The default is `None`.
    fn keyboard_layout(&self) -> Option<&'static KeyboardLayout> {
        None
    }

    /// Reads the colors of single keys that a keyboard stores
    /// ([`StoredEffects::key_colors`](crate::StoredEffects::key_colors)): one for
    /// every part of its [layout](Self::keyboard_layout), black for a dark one.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`] if the device stores none, which is the
    /// default, or a transport/protocol error if talking to it fails.
    fn key_colors(&mut self) -> Result<KeyColors> {
        Err(no_key_colors())
    }

    /// Changes the stored colors of the parts in `colors` and keeps those of all
    /// others. Nothing is written if they have these colors already; a part for which
    /// the device holds no color has none, not even black. What the light shows is
    /// not changed: it shows them only in the effect
    /// [`StoredEffect::KeyColors`](crate::StoredEffect::KeyColors).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`], before anything is sent, if the device does
    /// not have one of the parts or stores no colors, which is the default.
    /// Returns a transport/protocol error if talking to it fails; it may have
    /// taken a part of the colors then.
    fn change_key_colors(&mut self, _colors: &KeyColors) -> Result<()> {
        Err(no_key_colors())
    }

    /// Reads the pairs of keys that a keyboard stores
    /// ([`Capabilities::key_pairs`]). Whether they are switched on is not told
    /// here, only by [`DeviceEvent::PairsSwitched`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`] if the device stores none, which is the
    /// default, or a transport/protocol error if talking to it fails.
    fn key_pairs(&mut self) -> Result<KeyPairs> {
        Err(no_key_pairs())
    }

    /// Stores `pair` on its two keys and changes no other key. The keys are read
    /// again first, and nothing is written if they hold the pair already, in either
    /// order.
    ///
    /// Returns [`TableOutcome::ChangedMeanwhile`] if one of them belongs to another
    /// pair or is [taken](KeyPairs::taken) by then, or if there is no room for one
    /// more pair.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`], before anything is sent, if both keys are the
    /// same one, if one of them can never be in a pair, or if the device stores no
    /// pairs, which is the default. Returns a transport/protocol error if talking to
    /// it fails; it may have stored [half of the pair](KeyPairs::halves) then.
    fn set_key_pair(&mut self, _pair: &KeyPair) -> Result<TableOutcome> {
        Err(no_key_pairs())
    }

    /// Makes `first` and `second`, a pair or [half of one](KeyPairs::halves), plain
    /// keys again and changes no other key. Only a key that holds the pair is
    /// changed, and nothing is written if both are plain already.
    ///
    /// Returns [`TableOutcome::ChangedMeanwhile`] if none of them holds the pair and
    /// one belongs to another pair or is [taken](KeyPairs::taken) by then.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::set_key_pair`].
    fn separate_keys(&mut self, _first: PartId, _second: PartId) -> Result<TableOutcome> {
        Err(no_key_pairs())
    }

    /// Reads what the keys do on `layer`, which a keyboard stores
    /// ([`Capabilities::stored_keys`]): all parts of its [layout](Self::keyboard_layout).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`] if the device stores none, which is the
    /// default, or a transport/protocol error if talking to it fails.
    fn stored_keys(&mut self, _layer: KeyLayer) -> Result<StoredKeys> {
        Err(no_stored_keys())
    }

    /// Makes one key do what `change` says and changes no other key. The keys are read
    /// again first, and nothing is written if the key does it already.
    ///
    /// Only a change about a macro, one that [was seen](KeyChange::seen) or is wanted, is
    /// written even then, because a write that broke off can look finished. To finish such
    /// a change, name the macro in `seen` again, also if the key reads as wanted by now.
    ///
    /// Returns [`TableOutcome::ChangedMeanwhile`] if it does something else by then
    /// than what [was seen](KeyChange::seen), also if it became one of a pair, or if it is
    /// to play a macro that the device does not hold.
    ///
    /// The factory reset is never put on a key: it is no [`KeyWork`](crate::KeyWork).
    /// For the key that has it from the factory, the default is to type itself.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`], before anything is sent, if the device does not
    /// have the key, if the key is [fixed](crate::StoredKeysSpec::fixed) or was seen
    /// as one of a pair, if the work is not [offered](crate::StoredKeysSpec), or if
    /// the device stores no keys, which is the default. Returns a transport/protocol
    /// error if talking to it fails, or if the key or the macro was changed after a first
    /// write broke off; it may have taken the change then.
    fn change_key(&mut self, _change: &KeyChange) -> Result<TableOutcome> {
        Err(no_stored_keys())
    }

    /// Reads whose macros a keyboard holds
    /// ([`StoredKeysSpec::macros`](crate::StoredKeysSpec::macros)): the slots `before` a
    /// change, those `after` it, or something else. Without a change both are the slots
    /// that the caller knows. What is in macros that are neither is not told, and not
    /// even read when their numbers and places show it already.
    ///
    /// The read may stop a macro that is being played.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`], before anything is sent, if the slots do not fit into
    /// the device or if it stores no macros, which is the default. Returns a
    /// transport/protocol error if talking to it fails.
    fn check_macros(
        &mut self,
        _before: &[MacroSlot],
        _after: &[MacroSlot],
    ) -> Result<StoredMacros> {
        Err(no_macros())
    }

    /// Replaces all macros, the slots `before`, by those `after`, and reads them back. They
    /// are read again first. All of them are always written, also if the device holds the
    /// slots after already, because a write that broke off can look like that. So it
    /// finishes [such a write](crate::MacroState::Mixed), and it works on a device without
    /// macros too.
    ///
    /// Returns [`TableOutcome::ChangedMeanwhile`] if it holds [something
    /// else](crate::MacroState::Foreign), or if a key plays a macro that would be taken
    /// away. Nothing was written then.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`], before anything is sent, if the slots do not fit into
    /// the device or if it stores no macros, which is the default. Returns a
    /// transport/protocol error if talking to it fails. The error tells whether a part
    /// of the write [was sent](MacroWriteError::was_sent).
    fn set_macros(
        &mut self,
        _before: &[MacroSlot],
        _after: &[MacroSlot],
    ) -> std::result::Result<TableOutcome, MacroWriteError> {
        Err(MacroWriteError {
            error: no_macros(),
            was_sent: false,
        })
    }

    /// Removes every macro, whoever stored it and in whatever state they are, without
    /// reading what is in them. First each key that plays one gets its default, on every
    /// layer; one without a known default does nothing then. Everything is always written,
    /// so after an error it can be called again.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Protocol`] if the device stores no macros, which is the default,
    /// or a transport/protocol error if talking to it fails; a part may be done then, but
    /// no key is left without its macro that had one.
    fn remove_macros(&mut self) -> Result<()> {
        Err(no_macros())
    }

    /// Returns the control over the lights of the device, and over what else it
    /// says ([`ComputerControl::control_capabilities`]), or `None` if a program
    /// cannot take it. The default has none.
    fn computer_control(&mut self) -> Option<&mut dyn ComputerControl> {
        None
    }

    /// Tells whether the device never reports on its own, so that the caller
    /// must call [`Self::refresh`] or [`Self::battery`] to learn its state,
    /// also to learn whether it is connected. Finding such a device sends
    /// nothing to it. The default is `false`.
    fn must_be_asked(&self) -> bool {
        false
    }

    /// Tells whether the device answers nothing while it sleeps, and reports
    /// [`DeviceEvent::Connected`] every time it wakes up, also when it did not
    /// report that it fell asleep. After a request without an answer the caller
    /// then keeps the device open and asks it nothing that it would have to wait for
    /// until that report. If the report [can be missing](Self::can_miss_waking), the
    /// device must say so, because nothing else brings it back.
    /// The default is `false`: a device without an answer is asked again by its
    /// [schedule](Self::ask_schedule), or looked for if it has none.
    fn reports_waking(&self) -> bool {
        false
    }

    /// Tells whether the report of a device that [reports waking](Self::reports_waking)
    /// can be missing. The caller then [asks it](Self::ask_if_awake) now and then while
    /// the user sees it. The default is `false`.
    fn can_miss_waking(&self) -> bool {
        false
    }

    /// Asks a device that [can miss a report](Self::can_miss_waking) whether it is
    /// awake after all. It must not wait for the answer, which comes as
    /// [`DeviceEvent::Heard`]: a device that sleeps gives none. The default asks
    /// nothing.
    ///
    /// # Errors
    ///
    /// Returns an error if the question cannot be sent.
    fn ask_if_awake(&mut self) -> Result<()> {
        Ok(())
    }

    /// Returns how often the device wants to be asked for its battery, or `None`
    /// if it reports the level on its own. The answers also tell whether it is
    /// there. The default has the usual times for a device that
    /// [must be asked](Self::must_be_asked), and none for every other one.
    ///
    /// A device that has times, but need not be asked for the rest, is asked with
    /// [`Self::try_battery`]. When it is silent it is asked on at these times,
    /// unless it [reports waking](Self::reports_waking): then not until that.
    fn ask_schedule(&self) -> Option<AskSchedule> {
        self.must_be_asked().then_some(AskSchedule::DEFAULT)
    }

    /// Reads the battery like [`Self::battery`], but sends no request twice, so
    /// that a device that sleeps holds up the caller as shortly as possible. A
    /// timeout means little then: the caller decides after how many of them the
    /// device counts as asleep, and the driver reports nothing because of one.
    /// The default is [`Self::battery`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Timeout`](crate::Error::Timeout) if the answer did not
    /// come, or another transport/protocol error if talking to the device fails.
    fn try_battery(&mut self) -> Result<Option<Battery>> {
        self.battery()
    }

    /// Reads all settings of the device again; [`Self::read`] then returns
    /// the new values. The default does nothing, for a device that reports
    /// its changes.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Timeout`](crate::Error::Timeout) if the device is
    /// switched off or out of range, and a transport error if its link is
    /// gone.
    fn refresh(&mut self) -> Result<()> {
        Ok(())
    }

    /// Takes over the changes that a device which
    /// [must be asked](Self::must_be_asked) has reported since the last
    /// request, without sending it anything; [`Self::read`] then returns the
    /// new values. Returns whether everything should be read again: changes may
    /// have been missed, or another program uses the device and would miss
    /// its answers. The default does nothing.
    ///
    /// # Errors
    ///
    /// Returns a transport error if the link of the device is gone.
    fn take_changes(&mut self) -> Result<bool> {
        Ok(false)
    }

    /// Reads the spare battery in the charging hub of a headset which
    /// [must be asked](Self::must_be_asked), or `None` if the headset does not tell it. It
    /// is asked for only while the page of the device is shown. The default is `None`.
    ///
    /// # Errors
    ///
    /// Returns a transport error if the link of the device is gone, and [`Error::Timeout`] if
    /// the device does not answer in time.
    fn spare_battery(&mut self) -> Result<Option<SpareBattery>> {
        Ok(None)
    }

    /// Tells whether the device holds its link open but is not connected to
    /// a mouse yet (a mouse that is paired and asleep). The caller must not
    /// talk to such a device, and [`DeviceEvent::Connected`] from it means
    /// "connect again", unless it does not wait any more after that event: then
    /// the driver is connected itself. The default is `false`.
    fn is_waiting(&self) -> bool {
        false
    }
}

/// Returns the error of a device that takes no backup back.
fn no_restore() -> Error {
    Error::Protocol {
        message: "the device cannot restore a backup".to_owned(),
    }
}

/// Returns the error of a device that stores no colors of single keys.
fn no_key_colors() -> Error {
    Error::Protocol {
        message: "the device stores no key colors".to_owned(),
    }
}

/// Returns the error of a device that stores no pairs of keys.
fn no_key_pairs() -> Error {
    Error::Protocol {
        message: "the device stores no key pairs".to_owned(),
    }
}

/// Returns the error of a device that stores no macros.
fn no_macros() -> Error {
    Error::Protocol {
        message: "the device stores no macros".to_owned(),
    }
}

/// Returns the error of a device that does not store what its keys do.
fn no_stored_keys() -> Error {
    Error::Protocol {
        message: "the device does not store what its keys do".to_owned(),
    }
}
