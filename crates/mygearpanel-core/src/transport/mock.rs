//! [`MockTransport`]: a fake [`Transport`] for driver tests.

use std::collections::VecDeque;
use std::time::Duration;

use super::Transport;
use crate::{Error, Result};

/// A fake [`Transport`] for tests.
///
/// It records every report written to it and answers reads with what was queued
/// in advance by [`MockTransport::push_response`] and
/// [`MockTransport::push_timeout`].
///
/// Available in this crate's tests and, for other crates, with the `testing`
/// feature.
///
/// # Examples
///
/// ```
/// use std::time::Duration;
///
/// use mygearpanel_core::{MockTransport, Transport};
///
/// let mut transport = MockTransport::new();
/// transport.push_response(vec![0xAA, 0xBB]);
///
/// transport.write(&[0x01, 0x02])?;
/// let mut buf = [0u8; 8];
/// let len = transport.read(&mut buf, Duration::from_millis(10))?;
///
/// assert_eq!(transport.written(), [vec![0x01, 0x02]]);
/// assert_eq!(&buf[..len], [0xAA, 0xBB]);
/// # Ok::<(), mygearpanel_core::Error>(())
/// ```
#[derive(Debug, Default)]
pub struct MockTransport {
    written: Vec<Vec<u8>>,
    written_features: Vec<Vec<u8>>,
    /// What the next reads return, oldest first; `None` is a timeout.
    responses: VecDeque<Option<Vec<u8>>>,
}

impl MockTransport {
    /// Creates a mock with nothing written and no queued responses.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Queues a report that the next [`Transport::read`] will return.
    pub fn push_response(&mut self, report: impl Into<Vec<u8>>) {
        self.responses.push_back(Some(report.into()));
    }

    /// Queues a timeout: the next [`Transport::read`] will return
    /// [`Error::Timeout`], as if no report arrived in time.
    pub fn push_timeout(&mut self) {
        self.responses.push_back(None);
    }

    /// Returns all reports written so far, oldest first.
    #[must_use]
    pub fn written(&self) -> &[Vec<u8>] {
        &self.written
    }

    /// Returns all feature reports written so far, oldest first.
    #[must_use]
    pub fn written_features(&self) -> &[Vec<u8>] {
        &self.written_features
    }
}

impl Transport for MockTransport {
    fn write(&mut self, report: &[u8]) -> Result<()> {
        self.written.push(report.to_vec());
        Ok(())
    }

    fn write_feature(&mut self, report: &[u8]) -> Result<()> {
        self.written_features.push(report.to_vec());
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8], _timeout: Duration) -> Result<usize> {
        let response = self.responses.pop_front().ok_or_else(|| Error::Transport {
            message: "mock: no response queued".to_owned(),
        })?;
        let report = response.ok_or(Error::Timeout)?;
        let Some(target) = buf.get_mut(..report.len()) else {
            return Err(Error::Transport {
                message: format!(
                    "mock: response of {} bytes does not fit in a {}-byte buffer",
                    report.len(),
                    buf.len()
                ),
            });
        };
        target.copy_from_slice(&report);
        Ok(report.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMEOUT: Duration = Duration::from_millis(1);

    #[test]
    fn mock_writes_are_recorded_in_order() {
        let mut transport = MockTransport::new();

        transport.write(&[1]).unwrap();
        transport.write(&[2, 3]).unwrap();

        assert_eq!(transport.written(), [vec![1], vec![2, 3]]);
    }

    #[test]
    fn mock_read_returns_queued_responses_in_order() {
        let mut transport = MockTransport::new();
        transport.push_response([0x10]);
        transport.push_response([0x20, 0x21]);
        let mut first = [0u8; 4];
        let mut second = [0u8; 4];

        let first_len = transport.read(&mut first, TIMEOUT).unwrap();
        let second_len = transport.read(&mut second, TIMEOUT).unwrap();

        assert_eq!(first[..first_len], [0x10]);
        assert_eq!(second[..second_len], [0x20, 0x21]);
    }

    #[test]
    fn mock_read_without_queued_response_fails() {
        let mut transport = MockTransport::new();
        let mut buf = [0u8; 4];

        let result = transport.read(&mut buf, TIMEOUT);

        assert!(matches!(result, Err(Error::Transport { .. })));
    }

    #[test]
    fn mock_read_returns_a_queued_timeout_in_its_turn() {
        let mut transport = MockTransport::new();
        transport.push_timeout();
        transport.push_response([0x10]);
        let mut buf = [0u8; 4];

        let first = transport.read(&mut buf, TIMEOUT);
        let second = transport.read(&mut buf, TIMEOUT);

        assert!(matches!(first, Err(Error::Timeout)));
        assert_eq!(second.unwrap(), 1);
    }

    #[test]
    fn mock_feature_writes_are_recorded_separately_in_order() {
        let mut transport = MockTransport::new();

        transport.write(&[0x10]).unwrap();
        transport.write_feature(&[0x61, 0x00]).unwrap();
        transport.write_feature(&[0x61, 0xff]).unwrap();

        assert_eq!(transport.written(), [vec![0x10]]);
        assert_eq!(
            transport.written_features(),
            [vec![0x61, 0x00], vec![0x61, 0xff]]
        );
    }

    #[test]
    fn mock_read_into_too_small_buffer_fails() {
        let mut transport = MockTransport::new();
        transport.push_response([1, 2, 3]);
        let mut buf = [0u8; 2];

        let result = transport.read(&mut buf, TIMEOUT);

        assert!(matches!(result, Err(Error::Transport { .. })));
    }
}
