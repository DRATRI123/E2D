use tokio_postgres::error::SqlState;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The change cannot be taken. The device shows the reason.
    #[error("refused: {reason} {detail}")]
    Refused {
        reason: &'static str,
        detail: String,
    },
    /// Wrong or ended sign-in, without saying what exactly.
    #[error("not signed in")]
    NotSignedIn,
    #[error("this device was removed")]
    Removed,
    #[error("not allowed")]
    NotAllowed,
    #[error("wrong name or password")]
    WrongPassword,
    #[error("too many tries")]
    TooManyTries,
    #[error("this code is wrong, used or too old")]
    BadCode,
    #[error("this sign-in name is taken")]
    LoginTaken,
    #[error("not found")]
    NotFound,
    #[error("invalid {0}")]
    Invalid(&'static str),
    #[error("the first copy of this business is not complete")]
    NotReady,
    #[error("the app is newer than the server")]
    NewerApp,
    #[error("database made by a newer server")]
    NewerServer,
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Db(#[from] tokio_postgres::Error),
    #[error(transparent)]
    Pool(#[from] deadpool_postgres::PoolError),
}

impl Error {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused { reason, .. } => reason,
            Self::NotSignedIn => "not_signed_in",
            Self::Removed => "removed",
            Self::NotAllowed => "not_allowed",
            Self::WrongPassword => "wrong_password",
            Self::TooManyTries => "too_many_tries",
            Self::BadCode => "bad_code",
            Self::LoginTaken => "login_taken",
            Self::NotFound => "not_found",
            Self::Invalid(_) => "invalid",
            Self::NotReady => "not_ready",
            Self::NewerApp => "newer_app",
            Self::NewerServer | Self::Json(_) | Self::Db(_) | Self::Pool(_) => "internal",
        }
    }
    /// For the log of the server: what kind of fault it was, without any value of a business.
    pub fn kind(&self) -> String {
        match self {
            Self::Db(e) => match e.as_db_error() {
                Some(d) => format!(
                    "database {} {}",
                    d.code().code(),
                    d.table().unwrap_or_default()
                ),
                None if e.is_closed() => "database connection lost".into(),
                None => "database".into(),
            },
            Self::Pool(_) => "no database connection".into(),
            other => other.code().into(),
        }
    }
}

pub(crate) fn refuse<T>(reason: &'static str, detail: impl Into<String>) -> Result<T> {
    Err(Error::Refused {
        reason,
        detail: detail.into(),
    })
}

/// A rule of the database that a change broke, as a refusal. Everything else, such as a lost
/// connection, stays an error, and the device tries again later.
pub(crate) fn as_refusal(e: Error) -> Error {
    let Error::Db(db) = &e else {
        return match e {
            Error::Json(j) => Error::Refused {
                reason: "bad_format",
                detail: j.to_string(),
            },
            other => other,
        };
    };
    let Some(d) = db.as_db_error() else { return e };
    let place = || {
        format!(
            "{} {}",
            d.table().unwrap_or_default(),
            d.constraint().unwrap_or_default()
        )
    };
    let reason = match d.code() {
        c if *c == SqlState::FOREIGN_KEY_VIOLATION => "missing",
        // Only one reversal of the same record can exist.
        c if *c == SqlState::UNIQUE_VIOLATION
            && d.constraint().is_some_and(|c| c.contains("reverses")) =>
        {
            "already_done"
        }
        c if *c == SqlState::UNIQUE_VIOLATION => "taken",
        c if c.code() == "P0B01" => "posted",
        c if c.code().starts_with("22") || c.code().starts_with("23") => "bad_value",
        _ => return e,
    };
    Error::Refused {
        reason,
        detail: place().trim().to_string(),
    }
}
