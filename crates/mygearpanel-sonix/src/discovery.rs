//! [`find_keyboards_noting`]: Sonix keyboards behind one HID collection.

use mygearpanel_core::{Error, Result, Transport};

use crate::driver::{SonixKeyboard, is_unknown_keyboard};
use crate::models::{Link, model_for, model_for_receiver};

/// Finds the Sonix keyboard behind one HID collection that takes requests,
/// unless `skip` names the product ID of the keyboard itself.
///
/// `link` and `product_id` belong to the collection and `product` is the USB
/// product name of a receiver; on the cable it is not looked at. `open` opens a
/// transport that also reads the status collection. A receiver whose name is
/// missing or not known is not even opened: it may belong to another keyboard. One that
/// is known, but whose keyboard does not answer, gives a
/// [waiting](mygearpanel_core::Device::is_waiting) keyboard.
///
/// `note` gets one line if opening it or the first request fails, so that a caller
/// can look again later. `unsupported` gets one line for a receiver or a keyboard
/// that is not known, because looking again would not change that.
#[must_use]
pub fn find_keyboards_noting<T: Transport>(
    link: Link,
    product_id: u16,
    product: Option<&str>,
    mut open: impl FnMut() -> Result<T>,
    skip: impl Fn(u16) -> bool,
    mut note: impl FnMut(String),
    mut unsupported: impl FnMut(String),
) -> Vec<SonixKeyboard<T>> {
    let model = match link {
        Link::Receiver => product.and_then(model_for_receiver),
        Link::Cable => model_for(product_id),
    };
    let Some(model) = model else {
        let reason = product.map_or_else(
            || "its product name could not be read".to_owned(),
            |product| format!("unknown product name {product:?}"),
        );
        unsupported(format!(
            "device {product_id:04X} is not supported: {reason}"
        ));
        return Vec::new();
    };
    if skip(model.product_id) {
        return Vec::new();
    }
    let transport = match open() {
        Ok(transport) => transport,
        Err(error) => {
            note(format!("probe of {product_id:04X}: open failed: {error}"));
            return Vec::new();
        }
    };
    match SonixKeyboard::connect(transport, link, Some(model)) {
        Ok(keyboard) => return vec![keyboard],
        Err(error) if is_unknown_keyboard(&error) => {
            unsupported(format!("device {product_id:04X} is not supported: {error}"));
        }
        Err(Error::Timeout) => note(format!("probe of {product_id:04X}: connect timed out")),
        Err(error) => note(format!(
            "probe of {product_id:04X}: connect failed: {error}"
        )),
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use mygearpanel_core::{Connection, Device, MockTransport};

    use super::*;
    use crate::models::RECEIVER_PRODUCT_ID;

    const RECEIVER_NAME: &str = "ALU104 Onionite WH 2.4G";
    const KEYBOARD_ID: u16 = 0x80CC;

    /// What one look for a keyboard gave.
    struct Look {
        keyboards: Vec<SonixKeyboard<MockTransport>>,
        opened: usize,
        notes: Vec<String>,
        unsupported: Vec<String>,
    }

    /// Looks for a keyboard on `link`; opening it gives `transport`.
    fn look(
        link: Link,
        product: Option<&str>,
        transport: Result<MockTransport>,
        skip: impl Fn(u16) -> bool,
    ) -> Look {
        let product_id = match link {
            Link::Receiver => RECEIVER_PRODUCT_ID,
            Link::Cable => KEYBOARD_ID,
        };
        let opened = Cell::new(0);
        let mut transport = Some(transport);
        let mut notes = Vec::new();
        let mut unsupported = Vec::new();
        let keyboards = find_keyboards_noting(
            link,
            product_id,
            product,
            || {
                opened.set(opened.get() + 1);
                transport.take().unwrap()
            },
            skip,
            |line| notes.push(line),
            |line| unsupported.push(line),
        );
        Look {
            keyboards,
            opened: opened.get(),
            notes,
            unsupported,
        }
    }

    /// Returns a transport on which nothing answers.
    fn silent() -> MockTransport {
        let mut transport = MockTransport::new();
        transport.push_timeout();
        transport.push_timeout();
        transport
    }

    /// Returns a transport on `link` whose keyboard says it is `product_id`.
    // capture: docs/protocols/captures/sonix-alu104-onionite.md, Device info,
    // receiver and cable; only the bytes that the driver reads
    fn answering(link: Link, product_id: u16) -> MockTransport {
        // The data length, offset and last flag of every packet.
        let (report_len, packets) = match link {
            Link::Receiver => (33, &[(24, 0, 0), (24, 24, 1)][..]),
            Link::Cable => (65, &[(48, 0, 1)][..]),
        };
        let mut transport = MockTransport::new();
        for &(len, offset, is_last) in packets {
            let mut reply = vec![0; report_len];
            reply[..8].copy_from_slice(&[0x00, 0x55, 0x10, len, offset, 0x00, 0x00, is_last]);
            if offset == 0 {
                reply[9 + 6..9 + 8].copy_from_slice(&product_id.to_le_bytes());
                reply[9 + 17] = 0x1F;
            }
            transport.push_timeout();
            transport.push_response(reply);
        }
        transport
    }

    #[test]
    fn receiver_of_another_brand_is_not_even_opened() {
        let look = look(
            Link::Receiver,
            Some("2.4G Wireless Device"),
            Ok(silent()),
            |_| false,
        );

        assert!(look.keyboards.is_empty());
        assert_eq!(look.opened, 0);
        assert_eq!(look.notes, [""; 0]);
        assert_eq!(
            look.unsupported,
            [r#"device FEFE is not supported: unknown product name "2.4G Wireless Device""#]
        );
    }

    #[test]
    fn receiver_without_a_product_name_is_not_opened() {
        let look = look(Link::Receiver, None, Ok(silent()), |_| false);

        assert!(look.keyboards.is_empty());
        assert_eq!(look.opened, 0);
        assert_eq!(look.notes, [""; 0]);
        assert_eq!(
            look.unsupported,
            ["device FEFE is not supported: its product name could not be read"]
        );
    }

    #[test]
    fn sleeping_keyboard_behind_a_known_receiver_is_waiting() {
        let look = look(Link::Receiver, Some(RECEIVER_NAME), Ok(silent()), |_| false);

        assert_eq!(look.keyboards.len(), 1);
        assert!(look.keyboards[0].is_waiting());
        assert_eq!(look.keyboards[0].info().product_id, KEYBOARD_ID);
        assert_eq!(look.notes, [""; 0]);
        assert_eq!(look.unsupported, [""; 0]);
    }

    #[test]
    fn keyboard_that_answers_is_found_in_any_color() {
        for (link, product, connection) in [
            (Link::Cable, None, Connection::Wired),
            (Link::Receiver, Some(RECEIVER_NAME), Connection::Wireless),
            (
                Link::Receiver,
                Some("ALU104 Onionite Dark 2.4G"),
                Connection::Wireless,
            ),
        ] {
            let look = look(link, product, Ok(answering(link, KEYBOARD_ID)), |_| false);

            assert_eq!(look.keyboards.len(), 1);
            assert_eq!(look.keyboards[0].connection(), connection);
            assert!(!look.keyboards[0].is_waiting());
            assert_eq!(look.notes, [""; 0]);
            assert_eq!(look.unsupported, [""; 0]);
        }
    }

    #[test]
    fn keyboard_in_use_is_not_opened_again() {
        for (link, product) in [(Link::Receiver, Some(RECEIVER_NAME)), (Link::Cable, None)] {
            let look = look(link, product, Ok(silent()), |id| id == KEYBOARD_ID);

            assert!(look.keyboards.is_empty());
            assert_eq!(look.opened, 0);
            assert_eq!(look.notes, [""; 0]);
            assert_eq!(look.unsupported, [""; 0]);
        }
    }

    #[test]
    fn keyboard_that_is_not_known_is_unsupported_and_not_noted() {
        // The name of a receiver is not enough: the keyboard itself must be known.
        for (link, product) in [
            (Link::Cable, None),
            (Link::Receiver, Some(RECEIVER_NAME)),
            (Link::Receiver, Some("ALU104 Onionite II 2.4G")),
        ] {
            let look = look(link, product, Ok(answering(link, 0x80CD)), |_| false);

            assert!(look.keyboards.is_empty());
            assert_eq!(look.opened, 1);
            assert_eq!(look.notes, [""; 0]);
            assert_eq!(look.unsupported.len(), 1);
            let line = &look.unsupported[0];
            assert!(line.contains("0x80cd"), "{line}");
        }
    }

    #[test]
    fn keyboard_that_cannot_be_opened_or_asked_is_noted() {
        for (transport, noted) in [
            (Err(Error::Disconnected), "open failed"),
            (Ok(silent()), "connect timed out"),
            // The mock has nothing queued, which is a transport error.
            (Ok(MockTransport::new()), "connect failed"),
        ] {
            let look = look(Link::Cable, None, transport, |_| false);

            assert!(look.keyboards.is_empty());
            assert_eq!(look.notes.len(), 1);
            assert!(look.notes[0].contains(noted), "{}", look.notes[0]);
            assert_eq!(look.unsupported, [""; 0]);
        }
    }
}
