//! Encryption for a server without a domain name, such as a PC in the shop. It makes its own
//! certificate once; devices learn its fingerprint from the join code.
use rcgen::{CertifiedKey, generate_simple_self_signed};
use sha2::{Digest, Sha256};
use std::io::{Error, Result, Write};
use std::path::Path;
use std::sync::Arc;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::ServerConfig;
use tokio_rustls::rustls::crypto::aws_lc_rs::default_provider;
use tokio_rustls::rustls::pki_types::pem::PemObject;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer};

/// The name inside the certificate. Devices use it whatever the address of the PC is.
pub const NAME: &str = "businessos.internal";

pub struct Certificate {
    pub acceptor: TlsAcceptor,
    /// The first certificate as a file for devices.
    pub der: Vec<u8>,
    /// SHA-256 of it.
    pub fingerprint: String,
}

/// Reads `cert.pem` and `key.pem` of a folder, and makes them when they are not there.
pub fn load_or_make(dir: &Path) -> Result<Certificate> {
    let (cert, key) = (dir.join("cert.pem"), dir.join("key.pem"));
    if !cert.exists() && !key.exists() {
        std::fs::create_dir_all(dir)?;
        let CertifiedKey {
            cert: c,
            signing_key,
        } = generate_simple_self_signed([NAME.to_string()]).map_err(Error::other)?;
        write_new(&key, signing_key.serialize_pem().as_bytes())?;
        write_new(&cert, c.pem().as_bytes())?;
    }
    load(&cert, &key)
}

pub fn load(cert: &Path, key: &Path) -> Result<Certificate> {
    let chain: Vec<CertificateDer> = CertificateDer::pem_file_iter(cert)
        .and_then(Iterator::collect)
        .map_err(Error::other)?;
    let key = PrivateKeyDer::from_pem_file(key).map_err(Error::other)?;
    let der = chain
        .first()
        .ok_or_else(|| Error::other("no certificate in the file"))?
        .to_vec();
    let config = ServerConfig::builder_with_provider(Arc::new(default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(Error::other)?
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .map_err(Error::other)?;
    Ok(Certificate {
        acceptor: TlsAcceptor::from(Arc::new(config)),
        fingerprint: Sha256::digest(&der)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect(),
        der,
    })
}

/// Only the account of the server may read the key.
fn write_new(path: &Path, content: &[u8]) -> Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(content)
}
