//! The pages outside the app that it can open.

/// A page that a button opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// The list of supported devices in the repository.
    SupportedDevices,
}

impl Link {
    /// Returns the address that Windows opens.
    #[must_use]
    pub const fn uri(self) -> &'static str {
        match self {
            Self::SupportedDevices => {
                "https://github.com/infy1995/mygearpanel/blob/main/docs/DEVICES.md"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::REPOSITORY_URL;

    #[test]
    fn supported_devices_are_listed_in_the_repository() {
        let path = Link::SupportedDevices.uri().strip_prefix(REPOSITORY_URL);

        assert_eq!(path, Some("/blob/main/docs/DEVICES.md"));
    }
}
