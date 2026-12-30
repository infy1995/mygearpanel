//! [`find_mice`]: the HID++ mice reachable through one HID interface.
//!
//! The interface is a receiver or a mouse on a cable; a ping at device
//! index `0xFF` tells which (logitech.md, "Device index" and Root,
//! getProtocolVersion).

use std::ops::RangeInclusive;

use mygearpanel_core::{Connection, Error, Result, Transport};

use crate::driver::{
    FEATURE_ROOT_INDEX, LogitechMouse, REQUEST_TIMEOUT, exchange, exchange_report, is_unsupported,
};
use crate::models::model_for;
use crate::protocol::{
    PingReply, Request, decode_pairing_information, decode_ping, encode_pairing_information,
    encode_ping, is_register_reply_to,
};

/// Device index of a receiver itself, or of a device on a cable.
const RECEIVER_OR_CABLE: u8 = 0xFF;
/// Receiver slots asked for a mouse (logitech.md, "Decisions").
const RECEIVER_SLOTS: RangeInclusive<u8> = 1..=6;
/// Root getProtocolVersion, the ping.
const ROOT_PING: u8 = 1;
/// Times a slot's pairing information is asked for before the slot is
/// taken as empty (logitech.md, "Decisions").
const PAIRING_ATTEMPTS: usize = 2;
/// Byte the device echoes in its ping reply.
const PING_ECHO: u8 = 0x5A;

/// Finds the mice reachable through one HID interface.
///
/// `product_id` is the interface's USB product ID and `open` opens a new
/// transport to it; every mouse found keeps one of its own. If index
/// `0xFF` answers in HID++ 2.0, the interface is a device on a cable and
/// that device is the mouse; if it answers in HID++ 1.0, it is a receiver,
/// and every slot with a paired device is tried. The model comes from the
/// mouse's own product ID ([`model_for`](crate::model_for)): the USB one
/// on a cable, the wireless one from the receiver's pairing information
/// behind a receiver.
///
/// A paired mouse that is asleep behind a receiver is returned as a
/// [waiting](LogitechMouse::waiting) mouse that keeps a receiver handle.
/// An empty slot, a device that does not answer or lacks a feature the
/// driver needs is left out: finding nothing is not an error.
#[must_use]
pub fn find_mice<T: Transport>(
    product_id: u16,
    open: impl FnMut() -> Result<T>,
) -> Vec<LogitechMouse<T>> {
    find_mice_except(product_id, open, |_| false)
}

/// Finds the mice reachable through one HID interface, like [`find_mice`],
/// except those `skip` names.
///
/// `skip` gets a mouse's [`Model::product_id`](crate::Model::product_id)
/// before anything is sent to that mouse: a skipped mouse on a cable is not
/// even opened, a skipped mouse behind a receiver is not connected (only
/// the receiver's pairing information is read). A caller that already
/// talks to a mouse uses it to keep a second handle and a second connect
/// away from it.
#[must_use]
pub fn find_mice_except<T: Transport>(
    product_id: u16,
    open: impl FnMut() -> Result<T>,
    skip: impl Fn(u16) -> bool,
) -> Vec<LogitechMouse<T>> {
    find_mice_noting(product_id, open, skip, |_| {}, |_| {})
}

/// Finds the mice reachable through one HID interface, like
/// [`find_mice_except`], and calls `note` with one line for every step that
/// failed (an open, the ping, a pairing read or a connect): it timed out,
/// the transport broke or the answer was an error or made no sense.
///
/// A device may be left out because of such a failure, so a caller can look
/// again later; a timeout also makes discovery slow (logitech.md,
/// "Discovery cost"). An empty slot, a sleeping mouse and a device that is
/// no supported mouse are no failures.
///
/// The device that is no supported mouse gets one line in `unsupported`
/// instead: it answered, but it lacks a feature the driver needs or does not
/// speak HID++ 2.0, so looking again would not change that.
#[must_use]
pub fn find_mice_noting<T: Transport>(
    product_id: u16,
    mut open: impl FnMut() -> Result<T>,
    skip: impl Fn(u16) -> bool,
    mut note: impl FnMut(String),
    mut unsupported: impl FnMut(String),
) -> Vec<LogitechMouse<T>> {
    // A receiver's own product ID never names a mouse, so this skips only
    // a cable to a skipped mouse.
    let cable_model = model_for(product_id, Connection::Wired);
    if skip(cable_model.product_id()) {
        return Vec::new();
    }
    let mut failed = |what: &str, device: u16, error: &Error| {
        let how = match error {
            Error::Timeout => "timed out".to_owned(),
            Error::Disconnected => return,
            error if is_unsupported(error) => {
                unsupported(format!("device {device:04X} is not supported: {error}"));
                return;
            }
            error => format!("failed: {error}"),
        };
        note(format!("probe of {product_id:04X}: {what} {how}"));
    };
    let mut probe = match open() {
        Ok(probe) => probe,
        Err(error) => {
            failed("open", product_id, &error);
            return Vec::new();
        }
    };
    match ping(&mut probe, RECEIVER_OR_CABLE) {
        Ok(PingReply::Hidpp20 { .. }) => {
            LogitechMouse::connect(probe, RECEIVER_OR_CABLE, &cable_model, Connection::Wired)
                .inspect_err(|error| {
                    failed("connect on the cable", cable_model.product_id(), error);
                })
                .into_iter()
                .collect()
        }
        Ok(PingReply::Hidpp10) => RECEIVER_SLOTS
            .filter_map(|slot| {
                let wireless_pid = paired_wireless_pid(&mut probe, slot)
                    .inspect_err(|error| {
                        failed(&format!("pairing read of slot {slot}"), product_id, error);
                    })
                    .ok()
                    .flatten()?;
                let model = model_for(wireless_pid, Connection::Wireless);
                if skip(model.product_id()) {
                    return None;
                }
                open()
                    .and_then(|transport| {
                        LogitechMouse::connect_or_wait(
                            transport,
                            slot,
                            &model,
                            Connection::Wireless,
                        )
                    })
                    .inspect_err(|error| {
                        failed(
                            &format!("connect of slot {slot}"),
                            model.product_id(),
                            error,
                        );
                    })
                    .ok()
            })
            .collect(),
        Err(error) => {
            failed("ping", product_id, &error);
            Vec::new()
        }
    }
}

/// Reads the wireless PID of the device paired in `slot` from the
/// receiver: `None` if the slot is empty, the error if the receiver does
/// not answer.
///
/// An error does not name the slot it is for, so it may answer another
/// program's request; the slot is asked once more before it counts as
/// empty.
fn paired_wireless_pid<T: Transport>(transport: &mut T, slot: u8) -> Result<Option<u16>> {
    let request = encode_pairing_information(slot);
    for _ in 0..PAIRING_ATTEMPTS {
        let answer = exchange_report(
            transport,
            &request,
            REQUEST_TIMEOUT,
            |answer| is_register_reply_to(&request, answer),
            |_| {},
        )?;
        if let Ok(pid) = decode_pairing_information(&answer, slot) {
            return Ok(Some(pid));
        }
    }
    Ok(None)
}

/// Pings `device_index` and tells what answered.
fn ping<T: Transport>(transport: &mut T, device_index: u8) -> Result<PingReply> {
    let request = Request {
        device_index,
        feature_index: FEATURE_ROOT_INDEX,
        function: ROOT_PING,
        params: encode_ping(PING_ECHO).to_vec(),
    };
    let answer = exchange(transport, &request, REQUEST_TIMEOUT, |_| {})?;
    decode_ping(&answer)
}
