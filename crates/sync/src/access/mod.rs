//! Roles and rights. The phone checks an action before it saves it, the server checks it again
//! before it accepts it, both with [`needs`]. [`visible`] removes what a person may not see
//! before anything is sent to that person's device.
mod needs;
#[cfg(test)]
mod tests;
mod visible;

use crate::Row;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub use needs::{COST_CODES, DocumentFact, EntryFact, Facts, Need, PaymentFact, covered, needs};
pub use visible::{visible, visible_ops};

macro_rules! rights {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Right { $($(#[$doc])* $name),* }
        impl Right {
            pub const ALL: &'static [Right] = &[$(Right::$name),*];
        }
    };
}

rights! {
    /// Quotations, orders, challans and bills.
    Sell, SellReturn, SellCancel,
    /// Another price than the usual one, or more discount than the limit of the role.
    ChangePrice, SellBelowStock, OverCredit,
    ReceiveMoney, PayBack, CancelPayment, CashShift,
    EditParties, EditCredit, EditProducts, EditPrices,
    Buy, PaySupplier, AdjustStock, MoveStock, CountStock,
    Expenses, Bank, Books, LockBooks,
    SeeCost, SeeBooks, SeeReports, Gst, SeePrescriptions, SeeActivity,
    Export, Approve, Settings, Staff, Tasks,
}

impl Right {
    pub fn code(self) -> String {
        match json!(self) {
            Value::String(s) => s,
            _ => unreachable!("a right is written as text"),
        }
    }

    pub fn parse(code: &str) -> Option<Self> {
        serde_json::from_value(json!(code)).ok()
    }

    /// These cannot be used without seeing what goods cost, so they include that right.
    pub fn shows_cost(self) -> bool {
        use Right::*;
        matches!(
            self,
            Buy | PaySupplier
                | AdjustStock
                | MoveStock
                | CountStock
                | Books
                | LockBooks
                | SeeBooks
                | Bank
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Administrator,
    Manager,
    Accountant,
    Salesperson,
    WarehouseManager,
    Cashier,
    MarketingManager,
    Pharmacist,
    Delivery,
    ViewOnly,
}

impl Role {
    pub const ALL: [Role; 11] = [
        Role::Owner,
        Role::Administrator,
        Role::Manager,
        Role::Accountant,
        Role::Salesperson,
        Role::WarehouseManager,
        Role::Cashier,
        Role::MarketingManager,
        Role::Pharmacist,
        Role::Delivery,
        Role::ViewOnly,
    ];

    pub fn code(self) -> String {
        json!(self).as_str().unwrap_or_default().to_string()
    }

    pub fn parse(code: &str) -> Option<Self> {
        serde_json::from_value(json!(code)).ok()
    }

    fn rights(self) -> Vec<Right> {
        use Right::*;
        match self {
            Role::Owner | Role::Administrator => Right::ALL.to_vec(),
            Role::Manager => {
                let not = [LockBooks, Books, Staff, Settings];
                Right::ALL
                    .iter()
                    .copied()
                    .filter(|r| !not.contains(r))
                    .collect()
            }
            Role::Accountant => vec![
                ReceiveMoney,
                PayBack,
                CancelPayment,
                EditParties,
                EditCredit,
                Buy,
                PaySupplier,
                Expenses,
                Bank,
                Books,
                LockBooks,
                SeeCost,
                SeeBooks,
                SeeReports,
                Gst,
                SeeActivity,
                Export,
                Tasks,
            ],
            Role::Salesperson => vec![Sell, ReceiveMoney, EditParties, Tasks],
            Role::WarehouseManager => vec![
                Buy,
                AdjustStock,
                MoveStock,
                CountStock,
                EditProducts,
                SeeCost,
                Tasks,
            ],
            Role::Cashier => vec![Sell, ReceiveMoney, CashShift, EditParties, Tasks],
            Role::MarketingManager => vec![EditParties, SeeReports, Tasks],
            Role::Pharmacist => vec![
                Sell,
                SellReturn,
                ReceiveMoney,
                PayBack,
                CashShift,
                EditParties,
                EditProducts,
                SeePrescriptions,
                Tasks,
            ],
            Role::Delivery => vec![ReceiveMoney, Tasks],
            Role::ViewOnly => vec![SeeReports],
        }
    }
}

/// Up to these amounts no approval is needed. None: no limit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub discount_bp: Option<i64>,
    pub refund_paise: Option<i64>,
    pub payment_paise: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    All,
    Branch(String),
    Own(String),
}

/// What one person may do and see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    pub rights: BTreeSet<Right>,
    pub limits: Limits,
    pub scope: Scope,
    /// The person, to show own questions. Empty when it does not matter.
    pub user: String,
}

impl Access {
    /// The owner of a business, and everybody in an app that has no server.
    pub fn everything() -> Self {
        Self {
            rights: Right::ALL.iter().copied().collect(),
            limits: Limits::default(),
            scope: Scope::All,
            user: String::new(),
        }
    }

    pub fn of(role: Role, scope: Scope) -> Self {
        let limits = match role {
            Role::Cashier | Role::Salesperson | Role::Pharmacist => Limits {
                discount_bp: Some(1000),
                refund_paise: Some(200_000),
                payment_paise: None,
            },
            Role::Manager => Limits {
                discount_bp: Some(3000),
                refund_paise: Some(2_000_000),
                payment_paise: Some(10_000_000),
            },
            _ => Limits::default(),
        };
        let owner = matches!(role, Role::Owner | Role::Administrator);
        Self::with(
            role.rights(),
            limits,
            if owner { Scope::All } else { scope },
        )
    }

    pub fn with(rights: impl IntoIterator<Item = Right>, limits: Limits, scope: Scope) -> Self {
        let mut rights: BTreeSet<Right> = rights.into_iter().collect();
        if rights.iter().any(|r| r.shows_cost()) {
            rights.insert(Right::SeeCost);
        }
        Self {
            rights,
            limits,
            scope,
            user: String::new(),
        }
    }

    /// From the columns of `users` and `custom_roles`.
    pub fn from_rows(user: &Row, custom: Option<&Row>) -> Self {
        let text = |c: &str| {
            user.get(c)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let scope = match text("scope").as_str() {
            "branch" => Scope::Branch(text("branch_id")),
            "own" => Scope::Own(text("id")),
            _ => Scope::All,
        };
        if let Some(c) = custom {
            let parse = |name: &str| {
                c.get(name)
                    .and_then(Value::as_str)
                    .unwrap_or("{}")
                    .to_string()
            };
            // Codes of a newer version are skipped, not trusted.
            let codes: Vec<String> =
                serde_json::from_str(&parse("rights_json")).unwrap_or_default();
            let limits = serde_json::from_str(&parse("limits_json")).unwrap_or_default();
            let rights = codes.iter().filter_map(|c| Right::parse(c));
            return Self {
                user: text("id"),
                ..Self::with(rights, limits, scope)
            };
        }
        let all = match Role::parse(&text("role")) {
            Some(r) => Self::of(r, scope),
            None => Self::with([], Limits::default(), scope),
        };
        Self {
            user: text("id"),
            ..all
        }
    }

    pub fn has(&self, r: Right) -> bool {
        self.rights.contains(&r)
    }

    /// Changes whenever the person may see more or less than before.
    pub fn view_key(&self) -> String {
        use Right::*;
        let seen = [
            Buy,
            SeeCost,
            SeeBooks,
            Gst,
            SeePrescriptions,
            SeeActivity,
            Expenses,
            Bank,
            Approve,
            PaySupplier,
            Staff,
        ];
        let flags: String = seen
            .iter()
            .map(|r| if self.has(*r) { '1' } else { '0' })
            .collect();
        match &self.scope {
            Scope::All => flags,
            Scope::Branch(b) => format!("{flags}b{b}"),
            Scope::Own(u) => format!("{flags}u{u}"),
        }
    }

    /// Whether the right, with the limit of this person, covers the action.
    pub fn covers(&self, n: &Need) -> bool {
        if n.what == "attendance" && (n.entity.is_empty() || n.entity != self.user) {
            return self.has(Right::Approve);
        }
        let limit = match n.right {
            // Up to the limit nobody needs a right for a discount.
            Right::ChangePrice if n.what == "discount" => {
                return self.limits.discount_bp.is_none_or(|l| n.amount <= l);
            }
            Right::PayBack => self.limits.refund_paise,
            Right::PaySupplier => self.limits.payment_paise,
            _ => None,
        };
        self.has(n.right) && limit.is_none_or(|l| n.amount <= l)
    }
}
