//! One server, spoken to over HTTPS only. A server without a domain name is known by the
//! fingerprint of its certificate, which came with the join code.
use crate::{Fault, Result};
use flate2::{Compression, write::GzEncoder};
use rustls::crypto::aws_lc_rs::default_provider;
use serde::Serialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Duration;
use ureq::config::Config;
use ureq::http::{Response, Uri};
use ureq::tls::{Certificate, RootCerts, TlsConfig};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::{Agent, Body, RequestBuilder, typestate};

/// The name inside a certificate that a server made itself.
const NAME: &str = "businessos.internal";
const SMALL_ANSWER: u64 = 64 << 20;

pub struct Client {
    agent: Agent,
    base: String,
}

/// Finds the real address of a server whose certificate has the common name.
#[derive(Debug)]
struct RealAddress(Uri, DefaultResolver);

impl Resolver for RealAddress {
    fn resolve(
        &self,
        _: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        self.1.resolve(&self.0, config, timeout)
    }
}

fn tls(roots: Option<Certificate<'static>>, check: bool) -> TlsConfig {
    let roots = match roots {
        Some(c) => RootCerts::Specific(Arc::new(vec![c])),
        None => RootCerts::WebPki,
    };
    TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(default_provider()))
        .root_certs(roots)
        .disable_verification(!check)
        .build()
}

fn settings(tls: TlsConfig) -> ureq::config::ConfigBuilder<typestate::AgentScope> {
    Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .max_redirects(0)
        .user_agent("BusinessOS")
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(120)))
        .timeout_global(Some(Duration::from_secs(300)))
}

/// `https://host:port` from what a person typed.
pub fn clean_address(address: &str) -> Result<String> {
    let a = address.trim().trim_end_matches('/');
    let a = if a.contains("://") {
        a.to_string()
    } else {
        format!("https://{a}")
    };
    let uri: Uri = a.parse().map_err(|_| Fault::BadAddress)?;
    let host = uri.host().unwrap_or_default();
    // Without encryption only to a server on the same machine, for tests.
    let safe = uri.scheme_str() == Some("https")
        || (uri.scheme_str() == Some("http") && host == "127.0.0.1");
    if !safe || host.is_empty() || uri.path().len() > 1 || uri.query().is_some() || a.contains('@')
    {
        return Err(Fault::BadAddress);
    }
    Ok(a)
}

impl Client {
    pub fn new(address: &str, fingerprint: &str) -> Result<Self> {
        let base = clean_address(address)?;
        if fingerprint.is_empty() {
            return Ok(Self {
                agent: settings(tls(None, true)).build().new_agent(),
                base,
            });
        }
        let real: Uri = base.parse().map_err(|_| Fault::BadAddress)?;
        // Nothing secret goes over this connection. The certificate counts only if it is the one
        // of the join code.
        let open: Agent = settings(tls(None, false)).proxy(None).build().new_agent();
        let mut answer = open.get(format!("{base}/certificate")).call()?;
        let der = answer
            .body_mut()
            .with_config()
            .limit(64 << 10)
            .read_to_vec()?;
        let found: String = Sha256::digest(&der)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if !found.eq_ignore_ascii_case(fingerprint) {
            return Err(Fault::OtherServer);
        }
        let config = settings(tls(Some(Certificate::from_der(&der).to_owned()), true))
            .proxy(None)
            .build();
        let port = real.port_u16().unwrap_or(443);
        let resolver = RealAddress(real, DefaultResolver::default());
        Ok(Self {
            agent: Agent::with_parts(config, DefaultConnector::default(), resolver),
            base: format!("https://{NAME}:{port}"),
        })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str, token: &str) -> Result<T> {
        read(
            self.agent
                .get(self.url(path))
                .header("Authorization", bearer(token))
                .call()?,
        )
    }

    pub fn post<T: DeserializeOwned>(
        &self,
        path: &str,
        token: &str,
        body: &impl Serialize,
    ) -> Result<T> {
        let body = serde_json::to_vec(body)?;
        let mut request: RequestBuilder<_> = self
            .agent
            .post(self.url(path))
            .header("Content-Type", "application/json");
        if !token.is_empty() {
            request = request.header("Authorization", bearer(token));
        }
        if body.len() < 1024 {
            return read(request.send(&body[..])?);
        }
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&body)?;
        read(
            request
                .header("Content-Encoding", "gzip")
                .send(&gz.finish()?[..])?,
        )
    }

    pub fn put(&self, path: &str, token: &str, content: &[u8]) -> Result<()> {
        let request = self
            .agent
            .put(self.url(path))
            .header("Authorization", bearer(token));
        read::<serde_json::Value>(request.send(content)?).map(|_| ())
    }

    /// Sends a file without holding it in memory.
    pub fn send_file<T: DeserializeOwned>(
        &self,
        path: &str,
        token: &str,
        file: &std::fs::File,
    ) -> Result<T> {
        let size = file.metadata()?.len();
        let request = self
            .agent
            .post(self.url(path))
            .header("Authorization", bearer(token));
        let request = request.header("Content-Length", size.to_string());
        let request = request
            .config()
            .timeout_global(Some(Duration::from_secs(3600)))
            .build();
        read(request.send(ureq::SendBody::from_reader(&mut { file }))?)
    }

    pub fn bytes(&self, path: &str, token: &str, into: &mut impl Write) -> Result<u64> {
        let request = self
            .agent
            .get(self.url(path))
            .header("Authorization", bearer(token));
        let mut answer = request
            .config()
            .timeout_global(Some(Duration::from_secs(3600)))
            .build()
            .call()?;
        if !answer.status().is_success() {
            return Err(fault(&mut answer));
        }
        Ok(std::io::copy(&mut answer.body_mut().as_reader(), into)?)
    }
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

fn read<T: DeserializeOwned>(mut answer: Response<Body>) -> Result<T> {
    if !answer.status().is_success() {
        return Err(fault(&mut answer));
    }
    let mut text = Vec::new();
    answer
        .body_mut()
        .with_config()
        .limit(SMALL_ANSWER)
        .reader()
        .read_to_end(&mut text)?;
    serde_json::from_slice(&text).map_err(|_| Fault::OtherServer)
}

/// The code that the server sent, if it is our server at all.
fn fault(answer: &mut Response<Body>) -> Fault {
    #[derive(serde::Deserialize)]
    struct Said {
        error: String,
    }
    let text = answer
        .body_mut()
        .with_config()
        .limit(16 << 10)
        .read_to_vec()
        .unwrap_or_default();
    match serde_json::from_slice::<Said>(&text) {
        Ok(s) if s.error == "internal" => Fault::ServerDown,
        Ok(s) => Fault::Server(s.error),
        _ if answer.status().is_server_error() => Fault::ServerDown,
        _ if answer.status().as_u16() == 408 => Fault::Offline,
        _ => Fault::OtherServer,
    }
}
