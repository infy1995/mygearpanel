//! The Sonix keyboards MyGearPanel knows.

use mygearpanel_core::DeviceKind;

/// USB vendor ID of Sonix.
pub const VENDOR_ID: u16 = 0x0C45;

/// USB product ID of the receiver, which the keyboard also has on Bluetooth.
/// Receivers of other keyboards have it too, so only the product name tells which
/// keyboard belongs to it.
pub const RECEIVER_PRODUCT_ID: u16 = 0xFEFE;

/// How the USB product name of a receiver ends, after the color.
const RECEIVER_NAME_END: &str = " 2.4G";

/// Usage page of the collection of the receiver that takes requests.
const RECEIVER_USAGE_PAGE: u16 = 0xFF60;

/// Usage page of the collection of a keyboard on the cable that takes
/// requests.
const CABLE_USAGE_PAGE: u16 = 0xFF68;

/// Usage of the collections that take requests and send the replies.
const REQUEST_USAGE: u16 = 0x0061;

/// Usage page of the collection that reports the state of the connection.
const STATUS_USAGE_PAGE: u16 = 0xFFFF;

/// Usage of the collection that reports the state of the connection.
const STATUS_USAGE: u16 = 0x0001;

/// Every known Sonix model.
pub const MODELS: &[Model] = &[Model {
    name: "ALU104 Onionite",
    short_name: "Onionite",
    product_id: 0x80CC,
    kind: DeviceKind::Keyboard,
    receiver_name: "ALU104 Onionite",
    bluetooth_name: "ALU104 WL",
}];

/// One known Sonix model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    /// Name shown to the user.
    pub name: &'static str,
    /// The name where the full one does not fit
    /// ([`Device::short_name`](mygearpanel_core::Device::short_name)).
    pub short_name: &'static str,
    /// USB product ID of the keyboard itself, on the cable.
    pub product_id: u16,
    /// What sort of peripheral this is.
    pub kind: DeviceKind,
    /// How the USB product name of its receiver starts, before the color.
    pub receiver_name: &'static str,
    /// How its name on Bluetooth starts, before the number of the profile.
    pub bluetooth_name: &'static str,
}

/// The way requests reach a keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Link {
    /// Through the 2.4 GHz receiver.
    Receiver,
    /// Through the USB cable.
    Cable,
}

/// Returns the known Sonix model for `product_id`, or `None`.
#[must_use]
pub fn model_for(product_id: u16) -> Option<Model> {
    MODELS
        .iter()
        .copied()
        .find(|model| model.product_id == product_id)
}

/// Returns the known Sonix model whose receiver has the USB product name
/// `product`, or `None`. Nothing may be sent to a receiver without a model.
///
/// The name is that of the model, one word of letters for the color and `2.4G`.
/// Only the color `WH` was measured. A word that is no color, as in
/// "ALU104 Onionite II 2.4G", is taken too: that keyboard is asked for its product
/// ID, and [`SonixKeyboard::connect`](crate::SonixKeyboard::connect) refuses it if
/// the ID is another one.
#[must_use]
pub fn model_for_receiver(product: &str) -> Option<Model> {
    MODELS.iter().copied().find(|model| {
        product
            .strip_prefix(model.receiver_name)
            .and_then(|rest| rest.strip_prefix(' '))
            .and_then(|rest| rest.strip_suffix(RECEIVER_NAME_END))
            .is_some_and(is_word)
    })
}

/// Returns the known Sonix model with the name `name` on Bluetooth, or `None`.
///
/// The name is that of the model and `BT1`, `BT2` or `BT3`, for the profile that the
/// keyboard uses.
#[must_use]
pub fn model_for_bluetooth(name: &str) -> Option<Model> {
    MODELS.iter().copied().find(|model| {
        name.strip_prefix(model.bluetooth_name)
            .and_then(|rest| rest.strip_prefix(" BT"))
            .is_some_and(|profile| matches!(profile, "1" | "2" | "3"))
    })
}

/// Returns the link behind a HID collection, or `None` if it is not one that
/// takes requests. For [`Link::Receiver`] the model is still open: ask
/// [`model_for_receiver`].
#[must_use]
pub fn link_for(vendor_id: u16, product_id: u16, usage_page: u16, usage: u16) -> Option<Link> {
    if vendor_id != VENDOR_ID || usage != REQUEST_USAGE {
        return None;
    }
    match usage_page {
        RECEIVER_USAGE_PAGE if product_id == RECEIVER_PRODUCT_ID => Some(Link::Receiver),
        CABLE_USAGE_PAGE if model_for(product_id).is_some() => Some(Link::Cable),
        _ => None,
    }
}

/// Tells whether a HID collection is the status collection of a Sonix
/// keyboard or its receiver. Read it with
/// [`decode_status`](crate::decode_status).
#[must_use]
pub fn is_status_collection(vendor_id: u16, usage_page: u16, usage: u16) -> bool {
    vendor_id == VENDOR_ID && usage_page == STATUS_USAGE_PAGE && usage == STATUS_USAGE
}

/// Tells whether `text` is one word of ASCII letters.
fn is_word(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_alphabetic())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_for_receiver_takes_a_known_model_in_any_color() {
        // The last one is no color; its product ID tells.
        for product in [
            "ALU104 Onionite WH 2.4G",
            "ALU104 Onionite Dark 2.4G",
            "ALU104 Onionite II 2.4G",
        ] {
            let model = model_for_receiver(product);

            assert_eq!(model.map(|model| model.product_id), Some(0x80CC));
        }
    }

    #[test]
    fn model_for_receiver_refuses_every_other_form_of_the_name() {
        for product in [
            "2.4G Wireless Device",
            "ALU87 Onionite WH 2.4G",
            "ALU104 Onionite",
            "ALU104 Onionite 2.4G",
            "ALU104 Onionite  2.4G",
            "ALU104 Onionite  WH 2.4G",
            "ALU104 Onionite WH  2.4G",
            "ALU104 Onionite Dark Blue 2.4G",
            "ALU104 Onionite V2 2.4G",
            "ALU104 Onionite WH 2.4G 2",
            "ALU104 Onionite WH 2.4G ",
            "ALU104 Onionite WH",
            "ALU104 OnioniteWH 2.4G",
            "My ALU104 Onionite WH 2.4G",
            "",
        ] {
            assert_eq!(model_for_receiver(product), None, "{product:?}");
        }
    }

    #[test]
    fn model_for_bluetooth_takes_a_known_model_with_its_profile_only() {
        for name in ["ALU104 WL BT1", "ALU104 WL BT3"] {
            assert_eq!(model_for_bluetooth(name), Some(MODELS[0]), "{name:?}");
        }
        for name in [
            "ALU104 WL BT",
            "ALU104 WL BT4",
            "ALU104 WL BT12",
            "ALU104 WL",
            "ALU87 WL BT1",
            "",
        ] {
            assert_eq!(model_for_bluetooth(name), None, "{name:?}");
        }
    }

    #[test]
    fn model_for_does_not_know_the_receiver() {
        assert_eq!(model_for(0x80CC).unwrap().name, "ALU104 Onionite");
        assert_eq!(model_for(RECEIVER_PRODUCT_ID), None);
    }

    #[test]
    fn link_for_takes_only_the_request_collections() {
        assert_eq!(link_for(0x0C45, 0xFEFE, 0xFF60, 0x61), Some(Link::Receiver));
        assert_eq!(link_for(0x0C45, 0x80CC, 0xFF68, 0x61), Some(Link::Cable));
        for (vendor_id, product_id, usage_page, usage) in [
            (0x0C45, 0xFEFE, 0xFF59, 0x61),
            (0x0C45, 0xFEFE, 0xFF68, 0x61),
            (0x0C45, 0x80CC, 0xFF60, 0x61),
            (0x0C45, 0xFEFE, 0xFF60, 0x62),
            (0x0C45, 0x80CC, 0xFF68, 0x62),
            (0x0C45, 0x80CD, 0xFF68, 0x61),
            (0x0C46, 0xFEFE, 0xFF60, 0x61),
            (0x0C46, 0x80CC, 0xFF68, 0x61),
        ] {
            assert_eq!(link_for(vendor_id, product_id, usage_page, usage), None);
        }
    }

    #[test]
    fn is_status_collection_takes_only_the_status_collection() {
        assert!(is_status_collection(0x0C45, 0xFFFF, 0x01));
        assert!(!is_status_collection(0x0C46, 0xFFFF, 0x01));
        assert!(!is_status_collection(0x0C45, 0xFF60, 0x01));
        assert!(!is_status_collection(0x0C45, 0xFFFF, 0x61));
    }
}
