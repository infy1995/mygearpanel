//! [`HidInterfaceTransport`]: one HID interface, read through all of its
//! top-level collections at once.

use std::collections::VecDeque;
use std::fmt;
use std::time::Duration;

use mygearpanel_core::WaitHandle;
use windows::Win32::Foundation::{HANDLE, WAIT_FAILED};
use windows::Win32::System::Threading::WaitForMultipleObjects;

use super::{HidTransport, raw, timeout_millis, transport_error};
use crate::Error;

/// A HID interface whose reports arrive on more than one top-level
/// collection.
///
/// Windows opens every top-level collection of an interface as its own
/// path, and a report arrives only on the collection that declares its
/// report ID. A Logitech receiver, for example, sends replies as long
/// reports on one collection and its own errors as short reports on
/// another. This transport reads from all of them, so no answer is missed,
/// and writes a report to the collection whose output reports have its
/// length (a short report to the short collection), else to the main one.
///
/// Every collection keeps its own read pending (see [`HidTransport`]). A
/// read takes the reports that already arrived on any collection; when
/// none has, it waits for the first collection's event and takes what
/// arrived then. Reads that are still pending stay so for the next read.
pub struct HidInterfaceTransport {
    // The main collection: reports of no other collection's length go here.
    written: HidTransport,
    // The other collections, only read.
    others: Vec<HidTransport>,
    // Reports read but not yet returned, oldest first.
    received: VecDeque<Vec<u8>>,
}

/// Without the reports: those of a keyboard tell what is typed.
impl fmt::Debug for HidInterfaceTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HidInterfaceTransport")
            .field("collections", &self.collections().count())
            .field("received", &self.received.len())
            .finish_non_exhaustive()
    }
}

impl HidInterfaceTransport {
    /// Opens the main collection at `write_path` and the collections at
    /// `other_paths`; all of them are read, and a report goes to the one
    /// whose output length it has (else to the main one).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Windows`] if a collection cannot be opened or does
    /// not describe its reports.
    pub fn open(write_path: &str, other_paths: &[&str]) -> Result<Self, Error> {
        Ok(Self {
            written: HidTransport::open(write_path)?,
            others: other_paths
                .iter()
                .map(|path| HidTransport::open(path))
                .collect::<Result<_, _>>()?,
            received: VecDeque::new(),
        })
    }

    /// Returns every collection, the written one first.
    fn collections(&self) -> impl Iterator<Item = &HidTransport> {
        std::iter::once(&self.written).chain(&self.others)
    }

    /// Returns every collection, the written one first, to read from.
    fn collections_mut(&mut self) -> impl Iterator<Item = &mut HidTransport> {
        std::iter::once(&mut self.written).chain(&mut self.others)
    }

    /// Takes what arrived on any collection, waiting up to `timeout` for
    /// the first report when none has (a zero timeout does not wait).
    fn receive(&mut self, timeout: Duration) -> mygearpanel_core::Result<()> {
        let mut outcomes: Vec<_> = self
            .collections_mut()
            .map(|collection| collection.collect(Duration::ZERO))
            .collect();
        if !timeout.is_zero()
            && outcomes
                .iter()
                .all(|outcome| matches!(outcome, Err(mygearpanel_core::Error::Timeout)))
        {
            let events: Vec<HANDLE> = self
                .collections()
                .map(|collection| raw(&collection.read_event))
                .collect();
            // SAFETY: every handle is an open event owned by `self`, which
            // outlives the call.
            let waited = unsafe { WaitForMultipleObjects(&events, false, timeout_millis(timeout)) };
            if waited == WAIT_FAILED {
                let error = windows::core::Error::from_thread();
                outcomes.push(Err(transport_error(&error)));
            }
            outcomes.extend(
                self.collections_mut()
                    .map(|collection| collection.collect(Duration::ZERO)),
            );
        }
        settle(outcomes, &mut self.received)
    }
}

impl mygearpanel_core::Transport for HidInterfaceTransport {
    fn write(&mut self, report: &[u8]) -> mygearpanel_core::Result<()> {
        let lengths: Vec<usize> = self
            .collections()
            .map(|collection| collection.output_report_length)
            .collect();
        match collection_for_length(&lengths, report.len()).checked_sub(1) {
            Some(other) if other < self.others.len() => self.others[other].write(report),
            _ => self.written.write(report),
        }
    }

    fn write_feature(&mut self, report: &[u8]) -> mygearpanel_core::Result<()> {
        let lengths: Vec<usize> = self
            .collections()
            .map(|collection| collection.feature_report_length)
            .collect();
        match collection_for_length(&lengths, report.len()).checked_sub(1) {
            Some(other) if other < self.others.len() => self.others[other].write_feature(report),
            _ => self.written.write_feature(report),
        }
    }

    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> mygearpanel_core::Result<usize> {
        if self.received.is_empty() {
            self.receive(timeout)?;
        }
        let report = self
            .received
            .pop_front()
            .ok_or(mygearpanel_core::Error::Timeout)?;
        let copied = report.len().min(buf.len());
        buf[..copied].copy_from_slice(&report[..copied]);
        Ok(copied)
    }

    fn wait_handles(&self) -> Vec<WaitHandle> {
        self.collections().map(HidTransport::read_event).collect()
    }
}

/// Returns the index of the collection a report of `length` bytes is
/// written to: the first whose output reports have exactly that length,
/// else 0 (the main collection, which pads a shorter report).
fn collection_for_length(output_lengths: &[usize], length: usize) -> usize {
    output_lengths
        .iter()
        .position(|&output| output == length)
        .unwrap_or(0)
}

/// Keeps the reports collected, oldest first, and decides the error when
/// none arrived.
///
/// [`Timeout`](mygearpanel_core::Error::Timeout) from a collection only means
/// nothing came there. Without a report, the first other failure is the
/// error, else the read timed out.
fn settle(
    outcomes: Vec<mygearpanel_core::Result<Vec<u8>>>,
    received: &mut VecDeque<Vec<u8>>,
) -> mygearpanel_core::Result<()> {
    let before = received.len();
    let mut failure = None;
    // Reports are queued in collection order, not arrival order; the
    // caller matches each reply to its request, so the order is harmless.
    for outcome in outcomes {
        match outcome {
            Ok(report) => received.push_back(report),
            Err(mygearpanel_core::Error::Timeout) => {}
            Err(error) => {
                failure.get_or_insert(error);
            }
        }
    }
    match failure {
        _ if received.len() > before => Ok(()),
        Some(error) => Err(error),
        None => Err(mygearpanel_core::Error::Timeout),
    }
}

#[cfg(test)]
mod tests {
    use mygearpanel_core::Transport as _;

    use super::super::tests::{Device, is_signalled, loopback};
    use super::*;

    fn nothing_came() -> mygearpanel_core::Result<Vec<u8>> {
        Err(mygearpanel_core::Error::Timeout)
    }

    fn gone() -> mygearpanel_core::Result<Vec<u8>> {
        Err(mygearpanel_core::Error::Disconnected)
    }

    /// Opens an interface over two pipes: the main collection with reports
    /// of 4 bytes, the other with reports of 2.
    fn two_collections() -> (HidInterfaceTransport, Device, Device) {
        let (main_collection, main) = loopback(4, 4);
        let (other_collection, other) = loopback(2, 2);
        let transport = HidInterfaceTransport {
            written: main_collection,
            others: vec![other_collection],
            received: VecDeque::new(),
        };
        (transport, main, other)
    }

    #[test]
    fn read_returns_a_report_of_any_collection() {
        let (mut transport, _main, other) = two_collections();
        let mut buf = [0; 4];

        let before = transport.read(&mut buf, Duration::ZERO);
        other.send(&[7, 8]);
        let read = transport.read(&mut buf, Duration::from_secs(1));
        let after = transport.read(&mut buf, Duration::ZERO);

        assert!(matches!(before, Err(mygearpanel_core::Error::Timeout)));
        assert_eq!(read.ok(), Some(2));
        assert_eq!(buf[..2], [7, 8]);
        assert!(matches!(after, Err(mygearpanel_core::Error::Timeout)));
    }

    #[test]
    fn read_keeps_reports_of_both_collections() {
        let (mut transport, main, other) = two_collections();
        let mut buf = [0; 4];
        main.send(&[1, 2, 3, 4]);
        other.send(&[7, 8]);
        let handles = transport.wait_handles();
        assert!(is_signalled(handles[0], Duration::from_secs(1)));
        assert!(is_signalled(handles[1], Duration::from_secs(1)));

        let first = transport.read(&mut buf, Duration::ZERO);
        let first_report = buf;
        let second = transport.read(&mut buf, Duration::ZERO);

        assert_eq!(first.ok(), Some(4));
        assert_eq!(first_report, [1, 2, 3, 4]);
        assert_eq!(second.ok(), Some(2));
        assert_eq!(buf[..2], [7, 8]);
    }

    #[test]
    fn wait_handles_are_every_collections_read_event() {
        let (transport, _main, _other) = two_collections();

        assert_eq!(
            transport.wait_handles(),
            [
                transport.written.read_event(),
                transport.others[0].read_event()
            ]
        );
    }

    #[test]
    fn settle_keeps_every_report_in_collection_order() {
        let mut received = VecDeque::new();

        let result = settle(
            vec![Ok(vec![0x11]), nothing_came(), Ok(vec![0x10])],
            &mut received,
        );

        assert!(result.is_ok());
        assert_eq!(received, [vec![0x11], vec![0x10]]);
    }

    #[test]
    fn settle_with_only_cancelled_reads_is_timeout() {
        let mut received = VecDeque::new();

        let result = settle(vec![nothing_came(), nothing_came()], &mut received);

        assert!(matches!(result, Err(mygearpanel_core::Error::Timeout)));
    }

    #[test]
    fn settle_with_failure_and_no_report_is_its_error() {
        let mut received = VecDeque::new();

        let result = settle(vec![nothing_came(), gone()], &mut received);

        assert!(matches!(result, Err(mygearpanel_core::Error::Disconnected)));
    }

    #[test]
    fn settle_with_report_and_failure_keeps_the_report() {
        let mut received = VecDeque::new();

        let result = settle(vec![gone(), Ok(vec![0x10])], &mut received);

        assert!(result.is_ok());
        assert_eq!(received, [vec![0x10]]);
    }

    #[test]
    fn collection_for_length_picks_the_collection_of_that_length() {
        let lengths = [20, 7];

        assert_eq!(collection_for_length(&lengths, 20), 0);
        assert_eq!(collection_for_length(&lengths, 7), 1);
    }

    #[test]
    fn collection_for_length_without_match_is_the_first() {
        assert_eq!(collection_for_length(&[20, 7], 3), 0);
    }

    #[test]
    fn hid_interface_transport_is_send() {
        fn assert_send<T: Send>() {}

        assert_send::<HidInterfaceTransport>();
    }
}
