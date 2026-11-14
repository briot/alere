use crate::{
    account_kinds::AccountKind,
    commodities::Commodity,
    institutions::Institution,
    multi_values::MultiValue,
    transactions::{Split, Transaction},
};
use chrono::{DateTime, Local};
use std::sync::{Arc, RwLock};

/// How to display account name.
/// This includes the basename for the account (level 1), its parent (level 2),
/// and so on till a maximum level.
#[derive(Clone, Copy, Default)]
pub struct AccountNameDepth(usize);
impl AccountNameDepth {
    /// Only show the basename of the account
    #[must_use]
    pub fn basename() -> Self {
        AccountNameDepth(1)
    }

    /// Show all levels
    #[must_use]
    pub fn unlimited() -> Self {
        AccountNameDepth(usize::MAX)
    }

    /// Only show a limited number of levels
    #[must_use]
    pub fn limit(max: usize) -> Self {
        AccountNameDepth(max)
    }

    /// Increase the limit
    #[must_use]
    pub fn inc(&self, increment: usize) -> Self {
        if self.0 == usize::MAX {
            AccountNameDepth::unlimited()
        } else {
            AccountNameDepth(self.0 + increment)
        }
    }
}

#[derive(Default)]
pub struct AccountCollection {
    accounts: Vec<Account>,
}

impl AccountCollection {
    /// Register a new account.  This automatically sets the id
    #[allow(clippy::too_many_arguments)]
    pub fn add(
        &mut self,
        name: &str,
        kind: AccountKind,
        parent: Option<Account>,
        institution: Option<Institution>,
        description: Option<&str>,
        iban: Option<&str>,
        number: Option<&str>,
        closed: bool,
        opened_on: Option<DateTime<Local>>,
    ) -> Account {
        let a = Account(Arc::new(RwLock::new(AccountDetails {
            id: AccountId(
                self.accounts
                    .iter()
                    .map(|a| a.0.read().expect("account lock poisoned").id.0)
                    .max()
                    .unwrap_or(0)
                    + 1,
            ),
            name: name.into(),
            kind,
            parent,
            institution,
            _description: description.map(str::to_string),
            iban: iban.map(str::to_string),
            _number: number.map(str::to_string),
            closed,
            _opened_on: opened_on,
            display_commodity: None,
            transactions: Vec::new(),
            reconciliations: Vec::new(),
        })));
        self.accounts.push(a.clone());
        a
    }

    #[cfg(test)]
    pub fn add_dummy(&mut self, name: &str, kind: AccountKind) -> Account {
        self.add(name, kind, None, None, None, None, None, false, None)
    }

    pub fn iter(&self) -> impl Iterator<Item = Account> + '_ {
        self.accounts.iter().cloned()
    }

    /// Return the parent accounts of acc (not including acc itself).  The last
    /// element returned is the toplevel account, like Asset.
    pub fn iter_parents(
        &self,
        acc: &Account,
    ) -> impl Iterator<Item = Account> + '_ {
        pub struct ParentAccountIter {
            current: Option<Account>,
        }
        impl Iterator for ParentAccountIter {
            type Item = Account;
            fn next(&mut self) -> Option<Self::Item> {
                let p = match &self.current {
                    None => None,
                    Some(c) => c.get_parent().clone(),
                };
                self.current = p;
                self.current.clone()
            }
        }

        ParentAccountIter {
            current: Some(acc.clone()),
        }
    }
}

#[derive(Debug, Eq, PartialEq, Hash, Clone, Copy, Default, PartialOrd, Ord)]
pub struct AccountId(u16);

impl AccountId {
    #[must_use]
    pub fn as_u16(self) -> u16 {
        self.0
    }
}

#[derive(Clone, Debug)]
pub struct Reconciliation {
    pub timestamp: DateTime<Local>,
    pub total: MultiValue,
}

/// Either an actual bank account, or a category.
/// All accounts must be children of one of the five root accounts:
///    - Assets:    what the user owns
///    - Liability: what the user owes
///    - Equity:    what the world owes you (opening balances, transfers,...)
///    - Revenue
///    - Expenses
///
/// An account can contain multiple commodities.  For instance, an account
/// representing your employer could be used both for your salaries (what your
/// employer paid in exchange of your work) and for accrued vacations.
/// Or a brokerage account could contain both cash (USD) and shares of one or
/// more stocks.   An alternative is to create multiple children accounts, one
/// per commodity, but the flexibility is left to the user.

#[derive(Debug)] // NOT clone-able
struct AccountDetails {
    // Unique id for the lifetime of the repository.  We never reassign ids.
    id: AccountId,

    // Short name as displayed to users
    name: String,

    institution: Option<Institution>,
    parent: Option<Account>,
    _description: Option<String>,

    // Only for actual IBAN, not free-form
    iban: Option<String>,

    // Any code used by the bank to identify the account
    _number: Option<String>,

    closed: bool,

    // When the account was opened
    _opened_on: Option<DateTime<Local>>,

    // Preferred display commodity for import/export adapters.
    display_commodity: Option<Commodity>,

    kind: AccountKind,

    // The chronologically sorted list of transactions for which at least one
    // split applies to the account.
    transactions: Vec<Transaction>,

    reconciliations: Vec<Reconciliation>,
}

#[derive(Clone, Debug)]
pub struct Account(Arc<RwLock<AccountDetails>>);

impl Account {
    pub fn set_name(&mut self, name: &str) {
        self.0.write().expect("account lock poisoned").name = name.to_owned();
    }

    pub fn set_kind(&mut self, kind: AccountKind) {
        self.0.write().expect("account lock poisoned").kind = kind;
    }

    pub fn set_institution(&mut self, institution: Option<Institution>) {
        self.0.write().expect("account lock poisoned").institution =
            institution;
    }

    pub fn set_description(&mut self, description: Option<&str>) {
        self.0.write().expect("account lock poisoned")._description =
            description.map(str::to_owned);
    }

    pub fn set_number(&mut self, number: Option<&str>) {
        self.0.write().expect("account lock poisoned")._number =
            number.map(str::to_owned);
    }

    pub fn set_opened_on(&mut self, opened_on: Option<DateTime<Local>>) {
        self.0.write().expect("account lock poisoned")._opened_on = opened_on;
    }

    pub fn set_closed(&mut self, closed: bool) {
        self.0.write().expect("account lock poisoned").closed = closed;
    }

    fn name_internal(&self, kind: AccountNameDepth, into: &mut String) {
        let parent =
            self.0.read().expect("account lock poisoned").parent.clone();
        if kind.0 > 1
            && let Some(p) = parent
        {
            p.name_internal(AccountNameDepth(kind.0 - 1), into);
            into.push(':');
        }
        into.push_str(&self.0.read().expect("account lock poisoned").name);
    }

    /// Return the name of the account, including parents
    #[must_use]
    pub fn name(&self, kind: AccountNameDepth) -> String {
        let mut result = String::new();
        self.name_internal(kind, &mut result);
        result
    }

    pub fn set_parent(&mut self, parent: Account) {
        self.0.write().expect("account lock poisoned").parent = Some(parent);
    }

    #[must_use]
    pub fn get_parent(&self) -> Option<Account> {
        self.0.read().expect("account lock poisoned").parent.clone()
    }

    /// Return the institution to which an account belongs.  If the account
    /// itself doesn't specify this information, look in the parent account.
    #[must_use]
    pub fn get_institution(&self) -> Option<Institution> {
        let (institution, parent) = {
            let details = self.0.read().expect("account lock poisoned");
            (details.institution.clone(), details.parent.clone())
        };
        match institution {
            Some(inst) => Some(inst),
            None => parent.and_then(|p| p.get_institution()),
        }
    }

    /// Register a transaction for which one of the splits applies to self.
    /// It keeps the list of transactions sorted.
    pub fn add_transaction(&self, transaction: &Transaction) {
        //  ??? Fails because when we look at all the splits, we try to lock
        //  the Account that contains self, and self is already locked as
        //  mutable.
        match transaction.timestamp_for_account(self) {
            None => {
                panic!(
                    "Could not insert irrelevant transaction {:?} \
                        in account {:?}",
                    transaction, self
                );
            }
            Some(d) => {
                let transactions = self
                    .0
                    .read()
                    .expect("account lock poisoned")
                    .transactions
                    .clone();
                let pos = match transactions.binary_search_by(|tx| {
                    tx.timestamp_for_account(self).cmp(&Some(d))
                }) {
                    Ok(pos) | Err(pos) => pos,
                };
                self.0
                    .write()
                    .expect("account lock poisoned")
                    .transactions
                    .insert(pos, transaction.clone());
            }
        }
    }

    pub fn iter_transactions(&self) -> impl Iterator<Item = Transaction> + '_ {
        struct Iter<'b> {
            account: &'b Account,
            index: usize,
        }
        impl Iterator for Iter<'_> {
            type Item = Transaction;

            fn next(&mut self) -> Option<Self::Item> {
                let pos = self.index;
                self.index += 1;
                self.account
                    .0
                    .read()
                    .expect("account lock poisoned")
                    .transactions
                    .get(pos)
                    .cloned()
            }

            fn size_hint(&self) -> (usize, Option<usize>) {
                let len = self
                    .account
                    .0
                    .read()
                    .expect("account lock poisoned")
                    .transactions
                    .len();
                let size = len.saturating_sub(self.index);
                (size, Some(size))
            }
        }

        Iter {
            account: self,
            index: 0,
        }
    }

    pub fn for_each_split<F>(&self, mut cb: F)
    where
        F: FnMut(&Split),
    {
        self.iter_transactions().for_each(|tx| {
            tx.splits()
                .iter()
                .filter(|s| s.account == *self)
                .for_each(&mut cb)
        });
    }

    #[must_use]
    pub fn cmp_name(&self, right: &Account) -> std::cmp::Ordering {
        self.name(AccountNameDepth::basename())
            .cmp(&right.name(AccountNameDepth::basename()))
    }

    #[must_use]
    pub fn get_kind(&self) -> AccountKind {
        self.0.read().expect("account lock poisoned").kind.clone()
    }

    pub fn set_id(&mut self, id: AccountId) {
        self.0.write().expect("account lock poisoned").id = id;
    }

    #[must_use]
    pub fn get_id(&self) -> AccountId {
        self.0.read().expect("account lock poisoned").id
    }

    #[must_use]
    pub fn get_description(&self) -> String {
        self.0
            .read()
            .expect("account lock poisoned")
            ._description
            .clone()
            .unwrap_or_default()
    }

    #[must_use]
    pub fn get_number(&self) -> String {
        self.0
            .read()
            .expect("account lock poisoned")
            ._number
            .clone()
            .unwrap_or_default()
    }

    #[must_use]
    pub fn get_iban(&self) -> String {
        self.0
            .read()
            .expect("account lock poisoned")
            .iban
            .clone()
            .unwrap_or_default()
    }

    #[must_use]
    pub fn get_opened_on(&self) -> Option<DateTime<Local>> {
        self.0.read().expect("account lock poisoned")._opened_on
    }

    pub fn set_display_commodity(&mut self, commodity: Commodity) {
        self.0
            .write()
            .expect("account lock poisoned")
            .display_commodity = Some(commodity);
    }

    #[must_use]
    pub fn get_display_commodity(&self) -> Option<Commodity> {
        self.0
            .read()
            .expect("account lock poisoned")
            .display_commodity
            .clone()
    }

    pub fn set_iban(&mut self, iban: &str) {
        self.0.write().expect("account lock poisoned").iban =
            Some(iban.to_string());
    }

    pub fn add_reconciliation(&mut self, rec: Reconciliation) {
        self.0
            .write()
            .expect("account lock poisoned")
            .reconciliations
            .push(rec);
    }

    pub fn for_each_reconciliation<F>(&self, mut cb: F)
    where
        F: FnMut(&Reconciliation),
    {
        let reconciliations = self
            .0
            .read()
            .expect("account lock poisoned")
            .reconciliations
            .clone();
        for r in &reconciliations {
            cb(r);
        }
    }

    pub fn iter_reconciliations(
        &self,
    ) -> impl Iterator<Item = Reconciliation> + '_ {
        struct Iter<'b> {
            account: &'b Account,
            index: usize,
        }
        impl Iterator for Iter<'_> {
            type Item = Reconciliation;

            fn next(&mut self) -> Option<Self::Item> {
                let pos = self.index;
                self.index += 1;
                self.account
                    .0
                    .read()
                    .expect("account lock poisoned")
                    .reconciliations
                    .get(pos)
                    .cloned()
            }

            fn size_hint(&self) -> (usize, Option<usize>) {
                let len = self
                    .account
                    .0
                    .read()
                    .expect("account lock poisoned")
                    .reconciliations
                    .len();
                let size = len.saturating_sub(self.index);
                (size, Some(size))
            }
        }

        Iter {
            account: self,
            index: 0,
        }
    }

    pub fn close(&mut self) {
        self.0.write().expect("account lock poisoned").closed = true;
    }

    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.0.read().expect("account lock poisoned").closed
    }

    /// Get the date when the account was closed.
    /// TODO: Store explicit closed date instead of inferring from last transaction
    #[must_use]
    pub fn get_closed_date(&self) -> Option<DateTime<Local>> {
        if !self.is_closed() {
            return None;
        }
        let last_transaction = self
            .0
            .read()
            .expect("account lock poisoned")
            .transactions
            .last()
            .cloned();
        last_transaction.and_then(|tx| tx.splits().first().map(|s| s.post_ts))
    }
}

impl PartialEq for Account {
    fn eq(&self, other: &Self) -> bool {
        self.get_id() == other.get_id()
    }
}

impl Eq for Account {}
