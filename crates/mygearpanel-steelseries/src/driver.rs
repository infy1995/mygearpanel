//! [`SteelSeriesKeyboard`]: the [`Device`] driver for SteelSeries Apex keyboards.

use std::time::Duration;

use mygearpanel_core::{
    Battery, Brightness, Capabilities, Connection, Device, DeviceEvent, DeviceInfo, Error,
    KeyboardLayout, Lighting, Result, Setting, SettingKind, Transport, WaitHandle,
};

use crate::models::{KeyIdRange, Model};
use crate::protocol::{
    OLED_PIXELS_LEN, encode_direct_lighting, encode_oled_frame, encode_onboard_lighting,
};

/// A connected SteelSeries Apex keyboard.
#[derive(Debug)]
pub struct SteelSeriesKeyboard<T: Transport> {
    transport: T,
    info: DeviceInfo,
    capabilities: Capabilities,
    supported: Vec<SettingKind>,
    lighting_key_ranges: &'static [KeyIdRange],
    layout: Option<&'static KeyboardLayout>,
    lighting: Lighting,
    brightness: Brightness,
}

impl<T: Transport> SteelSeriesKeyboard<T> {
    /// Wraps an already opened transport for a known SteelSeries `model`.
    #[must_use]
    pub fn new(transport: T, model: &Model) -> Self {
        // Brightness comes before Lighting so restoring both saved settings on
        // connect applies the saved brightness once, in the single direct-RGB
        // report, without a 100% flash.
        let mut supported = Vec::new();
        if let Some(lighting) = model.lighting {
            if lighting.brightness.is_supported() {
                supported.push(SettingKind::Brightness);
            }
            if lighting.static_color || lighting.onboard {
                supported.push(SettingKind::Lighting);
            }
        }
        Self {
            transport,
            info: DeviceInfo {
                vendor_id: crate::VENDOR_ID,
                product_id: model.product_id,
                name: model.name.to_owned(),
                kind: model.kind,
            },
            capabilities: Capabilities {
                dpi: None,
                polling_rates: Vec::new(),
                lift_off: false,
                dpi_xy: false,
                battery: false,
                oled: model.oled,
                lighting: model.lighting,
            },
            supported,
            lighting_key_ranges: model.lighting_key_ranges,
            layout: model.layout,
            lighting: Lighting::Onboard,
            brightness: Brightness::FULL,
        }
    }
}

impl<T: Transport> Device for SteelSeriesKeyboard<T> {
    fn info(&self) -> &DeviceInfo {
        &self.info
    }

    fn supported_settings(&self) -> &[SettingKind] {
        &self.supported
    }

    fn apply(&mut self, setting: Setting) -> Result<()> {
        let kind = setting.kind();
        if !self.supported.contains(&kind) {
            return Err(Error::UnsupportedSetting(kind));
        }
        match setting {
            Setting::Lighting(Lighting::Static(color)) => {
                if !self
                    .capabilities
                    .lighting
                    .is_some_and(|caps| caps.static_color)
                {
                    return Err(Error::InvalidValue {
                        setting: kind,
                        reason: "static color is not supported by this device".to_owned(),
                    });
                }
                let report =
                    encode_direct_lighting(self.lighting_key_ranges, color, self.brightness)?;
                self.transport.write_feature(&report)?;
                self.lighting = Lighting::Static(color);
                Ok(())
            }
            Setting::Lighting(Lighting::Onboard) => {
                if !self.capabilities.lighting.is_some_and(|caps| caps.onboard) {
                    return Err(Error::InvalidValue {
                        setting: kind,
                        reason: "onboard lighting is not supported by this device".to_owned(),
                    });
                }
                let report = encode_onboard_lighting();
                self.transport.write(&report)?;
                self.lighting = Lighting::Onboard;
                Ok(())
            }
            Setting::Brightness(brightness) => {
                if let Lighting::Static(color) = self.lighting {
                    let report =
                        encode_direct_lighting(self.lighting_key_ranges, color, brightness)?;
                    self.transport.write_feature(&report)?;
                }
                self.brightness = brightness;
                Ok(())
            }
            Setting::Dpi(_)
            | Setting::DpiXy { .. }
            | Setting::PollingRate(_)
            | Setting::LiftOff(_)
            | Setting::Headset(_) => Err(Error::UnsupportedSetting(kind)),
        }
    }

    fn connection(&self) -> Connection {
        Connection::Wired
    }

    fn capabilities(&mut self) -> Result<Capabilities> {
        Ok(self.capabilities.clone())
    }

    fn read(&mut self, kind: SettingKind) -> Result<Option<Setting>> {
        if !self.supported.contains(&kind) {
            return Err(Error::UnsupportedSetting(kind));
        }
        // Apex Pro Gen 1 does not report its current direct RGB color or
        // brightness back over HID.
        Ok(None)
    }

    fn battery(&mut self) -> Result<Option<Battery>> {
        Ok(None)
    }

    fn poll_event(&mut self, timeout: Duration) -> Result<Option<DeviceEvent>> {
        let mut buf = [0_u8; 65];
        match self.transport.read(&mut buf, timeout) {
            Ok(_) | Err(Error::Timeout) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn write_oled(&mut self, pixels: &[u8]) -> Result<()> {
        if self.capabilities.oled.is_none() {
            return Err(Error::Transport {
                message: "OLED display is not supported by this device".to_owned(),
            });
        }
        let report = encode_oled_frame(pixels)?;
        self.transport.write_feature(&report)
    }

    fn clear_oled(&mut self) -> Result<()> {
        self.write_oled(&[0_u8; OLED_PIXELS_LEN])
    }

    fn keyboard_layout(&self) -> Option<&'static KeyboardLayout> {
        self.layout
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.transport.wait_handles()
    }
}
