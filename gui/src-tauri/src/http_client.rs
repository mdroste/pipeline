//! The one place reqwest clients start. reqwest is built without a bundled
//! crypto provider so the app links only ring, which tauri-plugin-updater
//! already requires; this installs it before the first client is configured.
//! A client built any other way panics on its first use of TLS.

pub(crate) mod api;

/// A reqwest client builder with the process-wide crypto provider installed.
#[allow(clippy::disallowed_methods)]
pub(crate) fn builder() -> reqwest::ClientBuilder {
    static PROVIDER: std::sync::Once = std::sync::Once::new();
    PROVIDER.call_once(|| {
        // The updater may have installed the same provider first; either works.
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
    reqwest::Client::builder()
}

#[cfg(test)]
mod tests {
    #[test]
    fn builds_a_tls_client() {
        super::builder().build().unwrap();
        assert!(rustls::crypto::CryptoProvider::get_default().is_some());
    }
}
