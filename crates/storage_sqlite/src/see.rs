//! What a person may look at. Records that a device may not have never arrive there; here is the
//! rest: totals that would be wrong without them are not shown either.
use crate::{Error, Result, Store};
use bos_sync::access::{Access, Need, Right, Scope};

fn not_allowed(right: Right) -> Error {
    Error::NotAllowed {
        entity: String::new(),
        needs: vec![Need {
            right,
            what: "look",
            entity: String::new(),
            amount: 0,
        }],
    }
}

/// The right that is missing for a report, if any.
pub(crate) fn missing_for(who: &Access, group: &str, key: &str, columns: &[&str]) -> Option<Right> {
    use Right::*;
    // One of these is enough.
    let any = |rights: &[Right]| rights.iter().all(|r| !who.has(*r)).then_some(rights[0]);
    let first = match (group, key) {
        ("accounts", "expenses") => any(&[SeeBooks, Expenses]),
        // Only the whole books give a true balance.
        ("accounts", _) | (_, "day-summary" | "month-summary") => any(&[SeeBooks]),
        ("gst", _) => any(&[Gst]),
        (_, "h1-register") => any(&[SeePrescriptions]),
        ("medicine", _) => any(&[SeeReports, SeePrescriptions, CountStock]),
        ("purchases", _) => any(&[SeeReports, Buy]).or(any(&[SeeCost])),
        ("stock", _) => any(&[SeeReports, CountStock, MoveStock, EditProducts]),
        (_, "payments" | "dues") => any(&[SeeReports, ReceiveMoney]),
        _ => any(&[SeeReports]),
    };
    let cost = columns.iter().any(|c| matches!(*c, "cost" | "profit"));
    first.or((cost && !who.has(SeeCost)).then_some(SeeCost))
}

impl Store {
    /// Whether this device holds all records, so the books can be checked on it.
    pub fn sees_everything(&self) -> Result<bool> {
        let a = self.access()?;
        let all = [
            Right::SeeCost,
            Right::SeeBooks,
            Right::SeePrescriptions,
            Right::Expenses,
        ];
        Ok(matches!(a.scope, Scope::All) && all.iter().all(|r| a.has(*r)))
    }

    pub(crate) fn may_look(&self, right: Right) -> Result<()> {
        if self.context()?.access.has(right) {
            Ok(())
        } else {
            Err(not_allowed(right))
        }
    }

    pub(crate) fn may_open_report(&self, group: &str, key: &str, columns: &[&str]) -> Result<()> {
        match missing_for(&self.context()?.access, group, key, columns) {
            Some(right) => Err(not_allowed(right)),
            None => Ok(()),
        }
    }
}
