//! [`HidInterfaceTransport`]: one HID interface, read through all of its
//! top-level collections at once.

use std::collections::VecDeque;
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_IO_PENDING, ERROR_OPERATION_ABORTED, HANDLE, WAIT_FAILED};
use windows::Win32::Storage::FileSystem::ReadFile;
use windows::Win32::System::IO::OVERLAPPED;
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
/// A read starts one overlapped read per collection and waits for the
/// first to finish. Before it returns it cancels the others and waits
/// until Windows is done with each; a report that arrived meanwhile is kept
/// for the next read, never dropped.
#[derive(Debug)]
pub struct HidInterfaceTransport {
    // The main collection: reports of no other collection's length go here.
    written: HidTransport,
    // The other collections, only read.
    others: Vec<HidTransport>,
    // Reports read but not yet returned, oldest first.
    received: VecDeque<Vec<u8>>,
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

    /// Reads from every collection at once, up to `timeout`, and keeps what
    /// arrived.
    fn receive(&mut self, timeout: Duration) -> omnigear_core::Result<()> {
        // Each read owns its buffer and overlapped structure on the heap, so
        // neither moves while Windows uses it.
        // A read still running when dropped is cancelled and waited for
        // (`Read`'s `Drop`), so its memory is never freed while Windows
        // uses it, even if this function returns early or panics.
        let mut reads: Vec<Read<'_>> = self.collections().map(Read::new).collect();
        for read in &mut reads {
            read.start();
        }

        let events: Vec<HANDLE> = reads
            .iter()
            .filter(|read| read.in_flight)
            .map(|read| raw(&read.collection.event))
            .collect();
        let mut outcomes = Vec::with_capacity(reads.len() + 1);
        if !events.is_empty() {
            // SAFETY: every handle is an open event owned by `self`, which
            // outlives the call.
            let waited = unsafe { WaitForMultipleObjects(&events, false, timeout_millis(timeout)) };
            if waited == WAIT_FAILED {
                outcomes.push(Err(windows::core::Error::from_thread()));
            }
        }

        // Every read that started is cancelled and waited for here, which
        // also collects what arrived.
        for read in &mut reads {
            outcomes.push(read.finish());
        }
        drop(reads);
        settle(outcomes, &mut self.received)
    }
}

impl omnigear_core::Transport for HidInterfaceTransport {
    fn write(&mut self, report: &[u8]) -> omnigear_core::Result<()> {
        let lengths: Vec<usize> = self
            .collections()
            .map(|collection| collection.output_report_length)
            .collect();
        match collection_for_length(&lengths, report.len()).checked_sub(1) {
            Some(other) if other < self.others.len() => self.others[other].write(report),
            _ => self.written.write(report),
        }
    }

    fn read(&mut self, buf: &mut [u8], timeout: Duration) -> omnigear_core::Result<usize> {
        if self.received.is_empty() {
            self.receive(timeout)?;
        }
        let report = self
            .received
            .pop_front()
            .ok_or(omnigear_core::Error::Timeout)?;
        let copied = report.len().min(buf.len());
        buf[..copied].copy_from_slice(&report[..copied]);
        Ok(copied)
    }
}

/// One overlapped read of one collection.
///
/// Dropping a read that still runs cancels it and waits until Windows is
/// done with its buffer and overlapped structure.
struct Read<'a> {
    collection: &'a HidTransport,
    overlapped: Box<OVERLAPPED>,
    report: Vec<u8>,
    // Whether Windows holds `overlapped` and `report`: the read started,
    // finished at once or not.
    in_flight: bool,
    // Why the read could not start.
    failure: Option<windows::core::Error>,
}

impl<'a> Read<'a> {
    /// Prepares a read of one whole input report of `collection`.
    fn new(collection: &'a HidTransport) -> Self {
        Self {
            collection,
            overlapped: Box::new(collection.overlapped()),
            report: vec![0; collection.input_report_length],
            in_flight: false,
            failure: None,
        }
    }

    /// Starts the read on its collection.
    fn start(&mut self) {
        // SAFETY: `report` and `overlapped` live on the heap and stay
        // untouched until `finish` or `drop` has waited for this read.
        let started = unsafe {
            ReadFile(
                raw(&self.collection.handle),
                Some(&mut self.report),
                None,
                Some(&raw mut *self.overlapped),
            )
        };
        match started {
            Ok(()) => self.in_flight = true,
            Err(error) if error.code() == ERROR_IO_PENDING.to_hresult() => self.in_flight = true,
            Err(error) => self.failure = Some(error),
        }
    }

    /// Cancels the read if it still runs, waits until Windows is done with
    /// it and returns the report it read.
    fn finish(&mut self) -> windows::core::Result<Vec<u8>> {
        if !self.in_flight {
            return Err(self.failure.take().unwrap_or_else(|| {
                windows::core::Error::from_hresult(ERROR_OPERATION_ABORTED.to_hresult())
            }));
        }
        let read = self.collection.cancel_and_wait(&mut self.overlapped);
        self.in_flight = false;
        let length = read?.min(self.report.len());
        Ok(self.report[..length].to_vec())
    }
}

impl Drop for Read<'_> {
    fn drop(&mut self) {
        if self.in_flight {
            // The outcome is not wanted any more; only the wait matters.
            let _ = self.collection.cancel_and_wait(&mut self.overlapped);
            self.in_flight = false;
        }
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

/// Keeps the reports of finished reads, oldest first, and decides the
/// error when none arrived.
///
/// A cancelled read (`ERROR_OPERATION_ABORTED`) only means nothing came.
/// Without a report, the first other failure is the error, else the read
/// timed out.
fn settle(
    outcomes: Vec<windows::core::Result<Vec<u8>>>,
    received: &mut VecDeque<Vec<u8>>,
) -> omnigear_core::Result<()> {
    let before = received.len();
    let mut failure = None;
    // Reports are queued in collection order, not arrival order; the
    // caller matches each reply to its request, so the order is harmless.
    for outcome in outcomes {
        match outcome {
            Ok(report) => received.push_back(report),
            Err(error) if error.code() == ERROR_OPERATION_ABORTED.to_hresult() => {}
            Err(error) => {
                failure.get_or_insert(error);
            }
        }
    }
    match failure {
        _ if received.len() > before => Ok(()),
        Some(error) => Err(transport_error(&error)),
        None => Err(omnigear_core::Error::Timeout),
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::ERROR_DEVICE_NOT_CONNECTED;

    use super::*;

    fn aborted() -> windows::core::Result<Vec<u8>> {
        Err(windows::core::Error::from_hresult(
            ERROR_OPERATION_ABORTED.to_hresult(),
        ))
    }

    fn gone() -> windows::core::Result<Vec<u8>> {
        Err(windows::core::Error::from_hresult(
            ERROR_DEVICE_NOT_CONNECTED.to_hresult(),
        ))
    }

    #[test]
    fn settle_keeps_every_report_in_collection_order() {
        let mut received = VecDeque::new();

        let result = settle(
            vec![Ok(vec![0x11]), aborted(), Ok(vec![0x10])],
            &mut received,
        );

        assert!(result.is_ok());
        assert_eq!(received, [vec![0x11], vec![0x10]]);
    }

    #[test]
    fn settle_with_only_cancelled_reads_is_timeout() {
        let mut received = VecDeque::new();

        let result = settle(vec![aborted(), aborted()], &mut received);

        assert!(matches!(result, Err(omnigear_core::Error::Timeout)));
    }

    #[test]
    fn settle_with_failure_and_no_report_is_its_error() {
        let mut received = VecDeque::new();

        let result = settle(vec![aborted(), gone()], &mut received);

        assert!(matches!(result, Err(omnigear_core::Error::Disconnected)));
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
