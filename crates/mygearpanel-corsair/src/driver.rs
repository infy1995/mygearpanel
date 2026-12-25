//! [`CorsairKeyboard`]: the [`Device`] driver for Corsair keyboards.

use std::time::{Duration, Instant};

use mygearpanel_core::{
    Battery, BrightnessControl, Capabilities, Connection, Device, DeviceEvent, DeviceInfo, Error,
    LightingCapabilities, PollingRate, Result, Setting, SettingKind, Transport, WaitHandle,
};

use crate::models::Model;
use crate::protocol::{
    Controller, Property, REPORT_LEN, decode_brightness, decode_controller, decode_polling_rate,
    decode_property, decode_written, encode_read_property, encode_set_brightness,
    encode_set_controller, encode_set_polling_rate, is_reply_to,
};

/// Longest wait for a reply. The recorded keyboard answered within 31 ms.
const REPLY_TIMEOUT: Duration = Duration::from_millis(500);

/// Most reports thrown away before a request; it only stops a keyboard that
/// never runs out of them.
const MAX_STALE_REPORTS: u32 = 100;

/// The settings the driver can change.
const SUPPORTED: [SettingKind; 2] = [SettingKind::PollingRate, SettingKind::Brightness];

/// A connected Corsair keyboard.
#[derive(Debug)]
pub struct CorsairKeyboard<T: Transport> {
    transport: T,
    info: DeviceInfo,
    /// Whether the reply to the last request is still on its way. A reply does
    /// not name its property, so it could pass for the next answer.
    is_reply_missing: bool,
    /// Whether the driver took the control and has not given it back.
    has_control: bool,
    /// Whether a reply to another program was seen.
    has_company: bool,
}

impl<T: Transport> CorsairKeyboard<T> {
    /// Wraps an already opened transport for a known Corsair `model`; sends
    /// nothing.
    #[must_use]
    pub fn new(transport: T, model: &Model) -> Self {
        Self {
            transport,
            info: DeviceInfo {
                vendor_id: crate::VENDOR_ID,
                product_id: model.product_id,
                name: model.name.to_owned(),
                kind: model.kind,
            },
            is_reply_missing: false,
            has_control: false,
            has_company: false,
        }
    }

    /// Reads the polling rate of the keyboard.
    fn polling_rate(&mut self) -> Result<PollingRate> {
        decode_polling_rate(self.property(Property::PollingRate)?)
    }

    /// Changes the polling rate, unless the keyboard has it already: every
    /// change makes it leave the USB bus for a moment.
    fn set_polling_rate(&mut self, rate: PollingRate) -> Result<()> {
        if self.polling_rate()? == rate {
            // The change before may have failed to do it.
            return self.give_control_back();
        }
        let request = encode_set_polling_rate(rate)?;
        let mut is_sent = false;
        let result = self.with_control(|keyboard| {
            keyboard.send(&request)?;
            is_sent = true;
            decode_written(&keyboard.receive(&request)?)
        });
        match result {
            // It took the rate and left, at the latest before it could get
            // the control back; it returns controlling itself.
            Err(Error::Disconnected) if is_sent => Ok(()),
            // Perhaps it is silent because it is about to leave.
            Err(Error::Timeout) if is_sent => match self.polling_rate() {
                Ok(current) if current == rate => unless_gone(self.give_control_back()),
                Err(Error::Disconnected) => Ok(()),
                _ => result,
            },
            _ => result,
        }
    }

    /// Runs `change` while the computer controls the keyboard, which refuses
    /// changes otherwise, and gives the control back, also after an error.
    ///
    /// If the computer has the control already, a program that was seen
    /// talking to the keyboard keeps it. Otherwise it was left behind, for
    /// example by a change whose last reply was lost, and is given back too.
    fn with_control(&mut self, change: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        if !self.has_control {
            let controller = decode_controller(self.property(Property::Controller)?)?;
            // Set first: a request whose reply is lost may have worked.
            self.has_control = controller == Controller::Keyboard || !self.has_company;
            if controller == Controller::Keyboard
                && let Err(error) =
                    self.write_property(&encode_set_controller(Controller::Computer))
            {
                // The first error tells more than a second one.
                let _ = self.give_control_back();
                return Err(error);
            }
        }
        let changed = change(self);
        let given_back = self.give_control_back();
        changed.and(given_back)
    }

    /// Lets the keyboard control itself again, if the driver took the control.
    fn give_control_back(&mut self) -> Result<()> {
        if self.has_control {
            let result = self.write_property(&encode_set_controller(Controller::Keyboard));
            // A keyboard that left the bus comes back controlling itself.
            self.has_control = !matches!(result, Ok(()) | Err(Error::Disconnected));
            result?;
        }
        Ok(())
    }

    /// Sends a write request and checks that the keyboard accepted it.
    fn write_property(&mut self, request: &[u8; REPORT_LEN]) -> Result<()> {
        self.send(request)?;
        decode_written(&self.receive(request)?)
    }

    /// Returns the value bytes of `property`.
    fn property(&mut self, property: Property) -> Result<[u8; 4]> {
        let request = encode_read_property(property);
        self.send(&request)?;
        decode_property(&self.receive(&request)?)
    }

    /// Sends `request` after throwing away the replies that nobody waits for
    /// any more.
    fn send(&mut self, request: &[u8; REPORT_LEN]) -> Result<()> {
        let mut wait = if self.is_reply_missing {
            REPLY_TIMEOUT
        } else {
            Duration::ZERO
        };
        for _ in 0..MAX_STALE_REPORTS {
            match self.transport.read(&mut [0; REPORT_LEN], wait) {
                Ok(_) => {
                    // At most one of them is our own late reply.
                    self.has_company |= !std::mem::take(&mut self.is_reply_missing);
                    wait = Duration::ZERO;
                }
                Err(Error::Timeout) => break,
                Err(error) => return Err(error),
            }
        }
        self.is_reply_missing = false;
        self.transport.write(request)
    }

    /// Waits for the reply to `request`, at most [`REPLY_TIMEOUT`].
    fn receive(&mut self, request: &[u8; REPORT_LEN]) -> Result<Vec<u8>> {
        let deadline = Instant::now() + REPLY_TIMEOUT;
        let mut buf = [0; REPORT_LEN];
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let result = if remaining.is_zero() {
                Err(Error::Timeout)
            } else {
                self.transport.read(&mut buf, remaining)
            };
            let len = match result {
                Ok(len) => len,
                Err(error) => {
                    self.is_reply_missing = matches!(error, Error::Timeout);
                    return Err(error);
                }
            };
            let report = buf.get(..len).unwrap_or_default();
            if is_reply_to(request, report) {
                return Ok(report.to_vec());
            }
            self.has_company = true;
        }
    }
}

impl<T: Transport> Device for CorsairKeyboard<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn supported_settings(&self) -> &[SettingKind] {
        &SUPPORTED
    }

    fn apply(&mut self, setting: Setting) -> Result<()> {
        match setting {
            Setting::PollingRate(rate) => self.set_polling_rate(rate),
            Setting::Brightness(brightness) => {
                let request = encode_set_brightness(brightness);
                self.with_control(|keyboard| keyboard.write_property(&request))
            }
            Setting::Dpi(_)
            | Setting::DpiXy { .. }
            | Setting::LiftOff(_)
            | Setting::Lighting(_)
            | Setting::Headset(_) => Err(Error::UnsupportedSetting(setting.kind())),
        }
    }

    fn connection(&self) -> Connection {
        Connection::Wired
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(Capabilities {
            dpi: None,
            polling_rates: PollingRate::ALL.to_vec(),
            lift_off: false,
            dpi_xy: false,
            battery: false,
            oled: None,
            lighting: Some(LightingCapabilities {
                static_color: false,
                onboard: false,
                brightness: BrightnessControl::Independent,
            }),
        })
    }

    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        match kind {
            SettingKind::PollingRate => self.polling_rate().map(Setting::PollingRate).map(Some),
            SettingKind::Brightness => {
                let brightness = decode_brightness(self.property(Property::Brightness)?)?;
                Ok(Some(Setting::Brightness(brightness)))
            }
            _ => Err(Error::UnsupportedSetting(kind)),
        }
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        Ok(None)
    }

    /// The control collection only sends replies, also those to other
    /// programs.
    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        match self.transport.read(&mut [0; REPORT_LEN], timeout) {
            // Our own late reply.
            Ok(_) if self.is_reply_missing => {
                self.is_reply_missing = false;
                Ok(None)
            }
            Ok(_) => {
                self.has_company = true;
                Ok(Some(DeviceEvent::OtherProgram))
            }
            Err(Error::Timeout) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.transport.wait_handles()
    }

    fn keeps_settings(&self) -> bool {
        true
    }
}

/// Takes a keyboard that left the bus for a success.
fn unless_gone(result: Result<()>) -> Result<()> {
    match result {
        Err(Error::Disconnected) => Ok(()),
        other => other,
    }
}
