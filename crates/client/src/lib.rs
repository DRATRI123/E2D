//! Talks to the server for one device: joining, sending, receiving, pictures and backups. The
//! store is never locked while the network is waited for, so billing goes on.
mod http;
mod steps;

pub use http::{Client, clean_address};
pub use steps::*;

pub type Result<T, E = Fault> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Fault {
    /// No network, or the server does not answer. Tried again later.
    #[error("no connection")]
    Offline,
    #[error("the server has a problem")]
    ServerDown,
    /// Something answers, but it is not our server, or its certificate is another one.
    #[error("this is not the server of the join code")]
    OtherServer,
    #[error("wrong address")]
    BadAddress,
    /// The server said no, with a stable code.
    #[error("{0}")]
    Server(String),
    #[error(transparent)]
    Store(#[from] bos_storage_sqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl Fault {
    pub fn code(&self) -> String {
        match self {
            Self::Offline => "offline".into(),
            Self::ServerDown => "server_down".into(),
            Self::OtherServer => "other_server".into(),
            Self::BadAddress => "bad_address".into(),
            Self::Server(code) => code.clone(),
            Self::Store(e) => e.code().0.into(),
            Self::Json(_) => "internal".into(),
        }
    }
}

impl From<ureq::Error> for Fault {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::Tls(_) | ureq::Error::Rustls(_) | ureq::Error::Protocol(_) => {
                Self::OtherServer
            }
            ureq::Error::Io(e) if e.get_ref().is_some_and(|i| i.is::<rustls::Error>()) => {
                Self::OtherServer
            }
            ureq::Error::BadUri(_) | ureq::Error::Http(_) => Self::BadAddress,
            _ => Self::Offline,
        }
    }
}

impl From<std::io::Error> for Fault {
    fn from(_: std::io::Error) -> Self {
        Self::Offline
    }
}
