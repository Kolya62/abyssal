// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Files from the internet: pictures of the Workshop's items, and the list of
//! Abyssal's own releases (`docs/ARCHITECTURE.md` §4).
//!
//! Only HTTPS, only reading, no cookies. A request says nothing of the player: no name, no version
//! of the system, no number of a machine.

use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

/// How requests name the program.
const NAME: &str = "abyssal";
/// The longest a request may take.
const PATIENCE: Duration = Duration::from_secs(20);

/// Why there is no answer.
#[derive(Debug, thiserror::Error)]
pub enum WebError {
    /// The address is none of HTTPS.
    #[error("only addresses with https:// are asked: {0}")]
    Address(String),
    /// No connection, or an answer that is no success.
    #[error("{0}")]
    Request(#[from] ureq::Error),
    /// The answer has ended early.
    #[error("the answer has broken off: {0}")]
    Read(#[from] std::io::Error),
    /// The answer is larger than expected.
    #[error("the answer has more than {0} bytes")]
    Large(usize),
}

fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        // The other provider needs a C++ build of its own; what is read here is public anyhow.
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        // Another part of the program may have chosen it before; it is the same one.
        let _ = provider.install_default();
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let config = ureq::Agent::config_builder()
            .https_only(true)
            .timeout_global(Some(PATIENCE))
            .user_agent(NAME)
            .tls_config(tls)
            .build();
        ureq::Agent::new_with_config(config)
    })
}

/// Reads what is at an address, `most` bytes at most. It takes as long as it takes: not for a thread that draws.
pub fn get(address: &str, most: usize) -> Result<Vec<u8>, WebError> {
    if !address.starts_with("https://") {
        return Err(WebError::Address(address.to_owned()));
    }
    let mut answer = agent().get(address).call()?;
    let mut out = Vec::new();
    // One byte more tells that there is more.
    let limit = most as u64 + 1;
    { answer.body_mut().as_reader() }
        .take(limit)
        .read_to_end(&mut out)?;
    if out.len() > most {
        return Err(WebError::Large(most));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_addresses_are_not_asked() {
        for address in ["http://example.org/a", "file:///etc/hosts", ""] {
            assert!(
                matches!(get(address, 10), Err(WebError::Address(_))),
                "{address}"
            );
        }
    }

    /// Run by hand with `cargo test -p abyssal-web -- --ignored`.
    #[test]
    #[ignore = "needs the internet"]
    fn a_page_is_read_up_to_its_limit() {
        let page = get("https://example.org/", 100_000).expect("a page");
        assert!(String::from_utf8_lossy(&page).contains("Example Domain"));
        assert!(matches!(
            get("https://example.org/", 10),
            Err(WebError::Large(10))
        ));
    }
}
