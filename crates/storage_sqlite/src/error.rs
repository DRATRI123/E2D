use bos_compliance_in::{DecisionError, GstinError};
use bos_documents::NumberError;
use bos_domain::{CalcError, Date};
use bos_security::PinError;

/// Every failure a use case can report. The UI translates [`Error::code`].
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("wrong key or damaged database")]
    CannotOpen,
    #[error("this data was made by a newer version of the app")]
    NewerData,
    #[error("set up the business first")]
    NoBusiness,
    #[error("the business is already set up")]
    AlreadySetUp,
    #[error("not found: {0}")]
    NotFound(&'static str),
    #[error("{0} is needed")]
    Required(&'static str),
    #[error("{0} is not valid")]
    Invalid(&'static str),
    #[error("phone number is already used by {0}")]
    PhoneExists(String),
    #[error("GSTIN is already used by {0}")]
    GstinExists(String),
    #[error("barcode is already used by {0}")]
    BarcodeExists(String),
    #[error("price of {0} is above its MRP")]
    AboveMrp(String),
    #[error("no tax rate for {category} on {date}")]
    NoTaxRate { category: String, date: Date },
    #[error("not enough stock of {name}: {available} left")]
    NotEnoughStock { name: String, available: String },
    #[error("{0} needs a prescription")]
    PrescriptionNeeded(String),
    #[error("expired: {0}")]
    Expired(String),
    #[error("this batch is stopped: {0}")]
    BatchBlocked(String),
    #[error("this batch has another expiry date: {0}")]
    BatchDiffers(String),
    #[error("{0} needs one serial number for each piece")]
    SerialsNeeded(String),
    #[error("this supplier bill is entered already: {0}")]
    BillEntered(String),
    #[error("nothing can be entered up to {0}")]
    PeriodLocked(Date),
    #[error("the printed total does not fit the lines, which come to {0} paise")]
    TotalDiffers(bos_domain::Paise),
    #[error("the coupon {0} cannot be used for this bill")]
    CouponNotValid(String),
    #[error("the customer would owe {0} paise more than allowed")]
    OverLimit(bos_domain::Paise),
    #[error("debit and credit differ by {0} paise")]
    NotBalanced(bos_domain::Paise),
    #[error("the account {0} follows the documents and takes no entries by hand")]
    ProtectedAccount(String),
    #[error("the account {0} still has a balance")]
    AccountInUse(String),
    #[error("this money is matched with the bank statement of {0}")]
    OnStatement(Date),
    #[error("a shift is open already")]
    ShiftOpen,
    #[error("the year {0} cannot be closed yet")]
    YearNotReady(String),
    #[error("goods with serial numbers must arrive at once")]
    TransferSerials,
    #[error("the costing method can only change at the start of a financial year")]
    CostingLocked,
    #[error("the phone date is before the last bill ({0})")]
    DateBeforeLastBill(Date),
    #[error("payment is more than the amount due")]
    PaymentTooLarge,
    #[error("the bill is cancelled")]
    BillCancelled,
    #[error("give the money back: this bill has no customer to keep it for")]
    RefundNeeded,
    #[error("cancel {0} first")]
    HasFollower(String),
    #[error("{0} is not open any more")]
    NotOpen(String),
    #[error("only {left} of {name} is left")]
    MoreThanLeft { name: String, left: String },
    #[error("the payment is already cancelled")]
    PaymentCancelled,
    #[error("part of this money was given back; cancel the refund first")]
    PaymentRefunded,
    #[error("the opening balance is already used")]
    OpeningUsed,
    #[error("card numbers must not be stored")]
    CardNumber,
    #[error("this belongs to another branch")]
    OtherBranch,
    #[error("the picture is too large")]
    PictureTooLarge,
    #[error("already in the list: {0}")]
    AlreadyExists(String),
    #[error("the data is in use; try again")]
    Busy,
    #[error("choose a longer backup password")]
    WeakPassword,
    #[error("set a backup password first")]
    NoBackupPassword,
    #[error("wrong backup password or recovery key")]
    WrongBackupPassword,
    #[error("the backup file is damaged or is not a backup: {0}")]
    BackupDamaged(String),
    #[error("wrong PIN; wait {wait_seconds} seconds")]
    WrongPin { wait_seconds: i64 },
    /// The person lacks a right. With an approval of `needs` for `entity` the action works.
    #[error("not allowed: {}", needs.iter().map(|n| n.right.code()).collect::<Vec<_>>().join(", "))]
    NotAllowed {
        entity: String,
        needs: Vec<bos_sync::access::Need>,
    },
    #[error("another device has taken over this draft")]
    OtherDevice,
    #[error("this device is still loading the data")]
    StillLoading,
    #[error("some changes were not sent yet")]
    NotSent,
    #[error("a change from the server does not fit: {0}")]
    BadChange(String),
    #[error(transparent)]
    Calc(#[from] CalcError),
    #[error(transparent)]
    Gstin(#[from] GstinError),
    #[error(transparent)]
    Decision(#[from] DecisionError),
    #[error(transparent)]
    Number(#[from] NumberError),
    #[error(transparent)]
    Pin(#[from] PinError),
    #[error(transparent)]
    Unbalanced(#[from] bos_ledger::Unbalanced),
    #[error("database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("file: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Date(#[from] bos_domain::BadDate),
    #[error("data: {0}")]
    Json(#[from] serde_json::Error),
}

impl Error {
    /// Stable code for translation, with an optional detail to show in the message.
    pub fn code(&self) -> (&'static str, String) {
        let none = String::new;
        match self {
            Self::CannotOpen => ("cannot_open", none()),
            Self::NewerData => ("newer_data", none()),
            Self::NoBusiness => ("no_business", none()),
            Self::AlreadySetUp => ("already_set_up", none()),
            Self::NotFound(w) => ("not_found", w.to_string()),
            Self::Required(w) => ("required", w.to_string()),
            Self::Invalid(w) => ("invalid", w.to_string()),
            Self::PhoneExists(n) => ("phone_exists", n.clone()),
            Self::GstinExists(n) => ("gstin_exists", n.clone()),
            Self::BarcodeExists(n) => ("barcode_exists", n.clone()),
            Self::AboveMrp(n) => ("above_mrp", n.clone()),
            Self::NoTaxRate { .. } => ("no_tax_rate", none()),
            Self::NotEnoughStock { name, available } if available.is_empty() => {
                ("not_enough_stock", name.clone())
            }
            Self::NotEnoughStock { name, available } => {
                ("not_enough_stock", format!("{name}: {available}"))
            }
            Self::PrescriptionNeeded(n) => ("prescription_needed", n.clone()),
            Self::Expired(n) => ("expired", n.clone()),
            Self::BatchBlocked(n) => ("batch_blocked", n.clone()),
            Self::BatchDiffers(n) => ("batch_differs", n.clone()),
            Self::SerialsNeeded(n) => ("serials_needed", n.clone()),
            Self::BillEntered(n) => ("bill_entered", n.clone()),
            Self::PeriodLocked(d) => ("period_locked", d.indian()),
            Self::TotalDiffers(p) => ("total_differs", bos_domain::format::money(*p)),
            Self::CouponNotValid(c) => ("coupon_not_valid", c.clone()),
            Self::OverLimit(p) => ("over_limit", bos_domain::format::money(*p)),
            Self::NotBalanced(p) => ("not_balanced", bos_domain::format::money(*p)),
            Self::ProtectedAccount(n) => ("protected_account", n.clone()),
            Self::AccountInUse(n) => ("account_in_use", n.clone()),
            Self::OnStatement(d) => ("on_statement", d.indian()),
            Self::ShiftOpen => ("shift_open", none()),
            Self::YearNotReady(y) => ("year_not_ready", y.clone()),
            Self::TransferSerials => ("transfer_serials", none()),
            Self::CostingLocked => ("costing_locked", none()),
            Self::DateBeforeLastBill(d) => ("date_before_last_bill", d.indian()),
            Self::PaymentTooLarge => ("payment_too_large", none()),
            Self::BillCancelled => ("bill_cancelled", none()),
            Self::RefundNeeded => ("refund_needed", none()),
            Self::HasFollower(n) => ("has_follower", n.clone()),
            Self::NotOpen(n) => ("not_open", n.clone()),
            Self::MoreThanLeft { name, left } => ("more_than_left", format!("{name}: {left}")),
            Self::PaymentCancelled => ("payment_cancelled", none()),
            Self::PaymentRefunded => ("payment_refunded", none()),
            Self::OpeningUsed => ("opening_used", none()),
            Self::CardNumber => ("card_number", none()),
            Self::OtherBranch => ("other_branch", none()),
            Self::PictureTooLarge => ("picture_too_large", none()),
            Self::AlreadyExists(n) => ("already_exists", n.clone()),
            Self::Busy => ("busy", none()),
            Self::WeakPassword => ("weak_password", none()),
            Self::NoBackupPassword => ("no_backup_password", none()),
            Self::WrongBackupPassword => ("wrong_backup_password", none()),
            Self::BackupDamaged(why) => ("backup_damaged", why.clone()),
            Self::NotAllowed { needs, .. } => (
                "not_allowed",
                needs.first().map(|n| n.right.code()).unwrap_or_default(),
            ),
            Self::OtherDevice => ("other_device", none()),
            Self::StillLoading => ("still_loading", none()),
            Self::NotSent => ("not_sent", none()),
            Self::BadChange(d) => ("bad_change", d.clone()),
            Self::WrongPin { wait_seconds } => ("wrong_pin", wait_seconds.to_string()),
            Self::Calc(e) => match e {
                CalcError::Empty => ("bill_empty", none()),
                CalcError::BadQuantity(n) => ("bad_quantity", n.to_string()),
                CalcError::BadPrice(n) => ("bad_price", n.to_string()),
                CalcError::LineDiscountTooLarge(n) => ("discount_too_large", n.to_string()),
                CalcError::InvoiceDiscountTooLarge => ("discount_too_large", none()),
                CalcError::BadRate(_) | CalcError::BadCharge(_) => ("internal", self.to_string()),
                CalcError::TooLarge => ("amount_too_large", none()),
            },
            Self::Gstin(GstinError::Format) => ("gstin_format", none()),
            Self::Gstin(GstinError::State) => ("gstin_state", none()),
            Self::Gstin(GstinError::Checksum) => ("gstin_checksum", none()),
            Self::Decision(DecisionError::SellerStateMissing) => ("seller_state_missing", none()),
            Self::Decision(DecisionError::CompositionInterState) => {
                ("composition_inter_state", none())
            }
            Self::Decision(DecisionError::CompositionZeroRated) => {
                ("composition_zero_rated", none())
            }
            Self::Pin(PinError::BadPin) => ("bad_pin", none()),
            Self::Io(_) => ("storage_full_or_blocked", none()),
            Self::Db(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::DiskFull =>
            {
                ("storage_full_or_blocked", none())
            }
            Self::Date(_)
            | Self::Number(_)
            | Self::Pin(_)
            | Self::Unbalanced(_)
            | Self::Db(_)
            | Self::Json(_) => ("internal", self.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<bos_security::backup::BackupError> for Error {
    fn from(e: bos_security::backup::BackupError) -> Self {
        use bos_security::backup::BackupError::*;
        match e {
            WeakPassword => Self::WeakPassword,
            WrongSecret => Self::WrongBackupPassword,
            NotABackup => Self::BackupDamaged("header".into()),
        }
    }
}
