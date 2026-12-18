use crate::importers::Exporter;
use crate::multi_values::{MultiValue, Operation, Value};
use crate::networth::Networth;
use crate::repositories::Repository;
use crate::times::{Instant, Intv};
use crate::tree_keys::Key;
use crate::{accounts::AccountNameDepth, formatters::Formatter};
use anyhow::Result;
use chrono::{Datelike, Local};
use itertools::min;
use rust_decimal::Decimal;
use std::fs;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

#[derive(Default)]
pub enum AssertionMode {
    // Never output assertions (to check that the current balance matches
    // between alere and hledger for instance)
    #[default]
    None,

    // We output the checks at the end, after all transactions, and for the
    // given list of timestamps.  When outputting for ledger, this should only
    // contain Instance::Now, because ledger checks in the order that things
    // are written.
    AtTime(Vec<Instant>),
}

#[derive(Default)]
pub struct Hledger {
    pub export_reconciliation: bool,
    pub assertions: AssertionMode,
    pub year_filter: Option<i32>,
    pub export_prices: bool,
}

impl Hledger {}

impl Hledger {
    /// Export a directory containing one journal and one price file per year,
    /// plus a top-level journal that includes them all.
    pub fn export_directory(
        &mut self,
        repo: &Repository,
        directory: &Path,
        format: &Formatter,
    ) -> Result<()> {
        fs::create_dir_all(directory)?;
        let commodities_name = "commodities.journal";
        let mut commodities =
            BufWriter::new(File::create(directory.join(commodities_name))?);
        self.write_commodities(repo, &mut commodities, format)?;
        commodities.flush()?;
        let mut years = std::collections::BTreeSet::new();
        for tx in repo.transactions.iter() {
            if let Some(split) = tx.splits().iter().next() {
                years.insert(split.post_ts.year());
            }
        }
        for prices in repo.prices.prices.values() {
            years.extend(prices.iter().map(|p| p.timestamp.year()));
        }
        let mut global =
            BufWriter::new(File::create(directory.join("hledger.journal"))?);
        writeln!(global, "include {commodities_name}")?;
        let last_year = years.last().copied();
        for year in years {
            let journal_name = format!("{year}.journal");
            let price_name = format!("{year}.prices.journal");
            let journal_path = directory.join(&journal_name);
            self.export_year(
                repo,
                &journal_path,
                format,
                year,
                Some(year) == last_year,
            )?;
            let mut prices =
                BufWriter::new(File::create(directory.join(&price_name))?);
            for ((from, to), entries) in &repo.prices.prices {
                for p in entries.iter().filter(|p| p.timestamp.year() == year) {
                    writeln!(
                        prices,
                        "P {} {} {} {}",
                        p.timestamp.date_naive(),
                        format.display_symbol(from),
                        p.price,
                        format.display_symbol(to)
                    )?;
                }
            }
            writeln!(global, "include {journal_name}")?;
            writeln!(global, "include {price_name}")?;
        }
        global.flush()?;
        Ok(())
    }

    fn write_commodities(
        &self,
        repo: &Repository,
        buf: &mut impl Write,
        format: &Formatter,
    ) -> Result<()> {
        for com in repo.commodities.iter_commodities() {
            buf.write_all(b"commodity ")?;
            let symbol = format.display_symbol(com);
            buf.write_all(symbol.as_bytes())?;
            if com.is_currency() {
                let aliases = [com.get_name(), com.get_symbol()]
                    .into_iter()
                    .filter(|alias| alias != &symbol)
                    .collect::<Vec<_>>();
                if !aliases.is_empty() {
                    buf.write_all(b"  ; ")?;
                    for (i, alias) in aliases.iter().enumerate() {
                        if i > 0 {
                            buf.write_all(b", ")?;
                        }
                        write!(buf, "alias: {}", quote_hledger_string(alias))?;
                    }
                }
            }
            buf.write_all(b"\n   format ")?;
            let v = Value {
                commodity: com.clone(),
                amount: Decimal::ONE_THOUSAND,
            };
            buf.write_all(v.display(format).as_bytes())?;
            buf.write_all(b"\n")?;
        }
        Ok(())
    }

    fn export_year(
        &mut self,
        repo: &Repository,
        path: &Path,
        format: &Formatter,
        year: i32,
        with_assertions: bool,
    ) -> Result<()> {
        self.year_filter = Some(year);
        self.export_prices = false;
        let assertions = if with_assertions {
            None
        } else {
            Some(std::mem::replace(&mut self.assertions, AssertionMode::None))
        };
        let result = self.export_file(repo, path, format);
        if let Some(assertions) = assertions {
            self.assertions = assertions;
        }
        self.year_filter = None;
        self.export_prices = true;
        result
    }
}

fn quote_hledger_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

impl Exporter for Hledger {
    fn export_file(
        &mut self,
        repo: &Repository,
        export_to: &Path,
        format: &Formatter,
    ) -> Result<()> {
        let file = File::create(export_to)?;
        let mut buf = BufWriter::new(file);
        let now = Local::now();

        if self.year_filter.is_none() {
            self.write_commodities(repo, &mut buf, format)?;
        }

        for tx in repo.transactions.iter() {
            let ts = min(tx.splits().iter().map(|s| s.post_ts)).unwrap();

            if self.year_filter.is_some_and(|year| ts.year() != year) {
                continue;
            }

            //  Do not output future/scheduled transactions.  This breaks
            //  assertions in ledger (though hledger is happy with them)
            if ts > now {
                continue;
            }

            buf.write_all(ts.date_naive().to_string().as_bytes())?;

            // ??? Should check if any split is reconciled
            buf.write_all(b" * ")?;

            //   if let Some(m) = tx.memo() {
            //       buf.write_all(m.as_bytes())?;
            //   }
            buf.write_all(b"\n")?;

            for split in tx.splits().iter() {
                buf.write_all(b"   ")?;
                buf.write_all(
                    split
                        .account
                        .name(AccountNameDepth::unlimited())
                        .as_bytes(),
                )?;
                buf.write_all(b"  ")?;

                match &split.operation {
                    Operation::Credit(mv) => {
                        buf.write_all(mv.display(format).as_bytes())?;
                    }
                    Operation::BuyAmount { qty, amount } => {
                        buf.write_all(qty.display(format).as_bytes())?;
                        if qty.amount.is_sign_positive() {
                            buf.write_all(
                                format!(" {{{}}}", split.post_ts.date_naive())
                                    .as_bytes(),
                            )?;
                        }
                        buf.write_all(b" @@ ")?;
                        buf.write_all(amount.abs().display(format).as_bytes())?;
                    }
                    Operation::BuyPrice { qty, price } => {
                        buf.write_all(qty.display(format).as_bytes())?;
                        if qty.amount.is_sign_positive() {
                            buf.write_all(
                                format!(" {{{}}}", split.post_ts.date_naive())
                                    .as_bytes(),
                            )?;
                        }
                        buf.write_all(b" @ ")?;
                        buf.write_all(price.display(format).as_bytes())?;
                    }
                    Operation::AddShares { qty } => {
                        buf.write_all(qty.display(format).as_bytes())?;
                    }
                    Operation::Reinvest { shares, amount } => {
                        buf.write_all(shares.display(format).as_bytes())?;
                        buf.write_all(
                            format!(" {{{}}}", split.post_ts.date_naive())
                                .as_bytes(),
                        )?;
                        buf.write_all(b" @@ ")?;
                        buf.write_all(amount.display(format).as_bytes())?;
                        buf.write_all(b"  ; reinvest")?;
                    }
                    Operation::Dividend => {
                        buf.write_all(b" ; dividend")?;
                    }
                    Operation::Split { ratio, commodity } => {
                        // hledger represents a split as a disposal and
                        // reacquisition at the existing total cost basis.

                        // ??? Inefficient, we should have a way to move
                        // forward in time rather than restart from start at
                        // each split.  But then transactions themselves might
                        // not be fully ordered.

                        let mut total = MultiValue::zero();
                        let mut basis = MultiValue::zero();
                        let mut lot_date = split.post_ts.date_naive();
                        let mut found_lot_date = false;

                        for tx in
                            repo.transactions.iter_for_account(&split.account)
                        {
                            for s in tx.splits().iter() {
                                // Only this account's postings contribute to
                                // its position; counterpart cash postings do
                                // not.
                                if s.account == split.account
                                    && s.post_ts < split.post_ts
                                {
                                    total.apply(&s.operation);
                                    let (qty, cost) = match &s.operation {
                                        Operation::BuyAmount {
                                            qty,
                                            amount,
                                        } => (Some(qty), Some(amount.clone())),
                                        Operation::BuyPrice { qty, price } => (
                                            Some(qty),
                                            Some(Value {
                                                amount: qty.amount
                                                    * price.amount,
                                                commodity: price
                                                    .commodity
                                                    .clone(),
                                            }),
                                        ),
                                        Operation::Reinvest { .. } => {
                                            (None, None)
                                        }
                                        _ => (None, None),
                                    };
                                    if let (Some(qty), Some(cost)) = (qty, cost)
                                    {
                                        if qty.commodity == *commodity
                                            && qty.amount.is_sign_positive()
                                        {
                                            if !found_lot_date {
                                                lot_date =
                                                    s.post_ts.date_naive();
                                                found_lot_date = true;
                                            }
                                            basis += &cost;
                                        }
                                    }
                                }
                            }
                        }

                        let before = total.clone();
                        let old_qty = before
                            .iter()
                            .find(|v| v.commodity == *commodity)
                            .unwrap_or_else(|| Value::zero(commodity));
                        let mut positive_basis = MultiValue::zero();
                        for value in basis.iter() {
                            positive_basis += value.abs();
                        }
                        let basis = positive_basis;
                        let new_qty = Value {
                            amount: old_qty.amount * ratio,
                            commodity: commodity.clone(),
                        };

                        buf.write_all((-&old_qty).display(format).as_bytes())?;
                        if !basis.is_zero() {
                            let cost = format!(
                                " {{{}}} @@ {}",
                                lot_date,
                                basis.display(format)
                            );
                            buf.write_all(cost.as_bytes())?;
                        }
                        buf.write_all(b"  ; split\n   ")?;
                        buf.write_all(
                            split
                                .account
                                .name(AccountNameDepth::unlimited())
                                .as_bytes(),
                        )?;
                        buf.write_all(b"  ")?;
                        buf.write_all(new_qty.display(format).as_bytes())?;
                        if !basis.is_zero() {
                            let cost = format!(
                                " {{{}}} @@ {}",
                                lot_date,
                                basis.display(format)
                            );
                            buf.write_all(cost.as_bytes())?;
                        }
                    }
                }
                buf.write_all(b"\n")?;
            }

            buf.write_all(b"\n")?;
        }

        // The reconciliations.
        // They do not work as checks, though: at the time the reconciliation
        // was performed, it is possible that some earlier transactions were
        // not Checked, so they would not have counted for the reconciliation.
        // But hledger takes all those earlier transactions when it computes
        // the total, so it will find a different value.
        if self.export_reconciliation {
            for acc in repo.accounts.iter() {
                if !acc.get_kind().is_networth() {
                    continue;
                }
                for rec in acc.iter_reconciliations() {
                    buf.write_all(
                        rec.timestamp.date_naive().to_string().as_bytes(),
                    )?;
                    buf.write_all(b" reconciliation\n  ")?;
                    buf.write_all(
                        acc.name(AccountNameDepth::unlimited()).as_bytes(),
                    )?;
                    buf.write_all(b"  0 = ")?;
                    buf.write_all(rec.total.display(format).as_bytes())?;
                    buf.write_all(b"\n\n")?;
                }
            }
        }

        // Export checks with balances we computed ourselves, to ensure hledger
        // and us have the same view of things
        match &self.assertions {
            AssertionMode::None => {}
            AssertionMode::AtTime(instants) => {
                let networth = Networth::new(
                    repo,
                    crate::networth::Settings {
                        hide_zero_rows: false,
                        hide_all_same: false,
                        group_by: crate::networth::GroupBy::None,
                        subtotals: false,
                        commodity: None, // show MultiValue, not Value
                        elide_boring_accounts: false,
                        intervals: instants
                            .iter()
                            .map(|ts| Intv::UpTo(ts.clone()))
                            .collect::<Vec<_>>(),
                    },
                    now,
                    |acc| acc.get_kind().is_networth(),
                )?;
                networth.tree.traverse(
                    |node| {
                        for (colidx, ts) in
                            networth.intervals.iter().enumerate()
                        {
                            if let Key::Account(acc) = &node.data.key {
                                buf.write_all(
                                    ts.intv
                                        .upper()
                                        .expect("Bounded interval")
                                        .date_naive()
                                        .to_string()
                                        .as_bytes(),
                                )?;
                                buf.write_all(b" asserts\n  ")?;
                                buf.write_all(
                                    acc.name(AccountNameDepth::unlimited())
                                        .as_bytes(),
                                )?;
                                buf.write_all(b"  0 = ")?;
                                buf.write_all(
                                    node.data
                                        .data
                                        .display_market_value(colidx, format)?
                                        .as_bytes(),
                                )?;
                                buf.write_all(b"\n\n")?;
                            } else {
                                anyhow::bail!(
                                    "Excepted account name".to_string()
                                );
                            }
                        }
                        Ok(())
                    },
                    true,
                )?;
            }
        }

        if self.export_prices {
            for ((from, to), pr) in &repo.prices.prices {
                for p in pr.iter().filter(|p| {
                    self.year_filter
                        .is_none_or(|year| p.timestamp.year() == year)
                }) {
                    buf.write_all(b"P ")?;
                    buf.write_all(
                        p.timestamp.date_naive().to_string().as_bytes(),
                    )?;
                    buf.write_all(b" ")?;
                    buf.write_all(format.display_symbol(from).as_bytes())?;
                    buf.write_all(b" ")?;
                    buf.write_all(p.price.to_string().as_bytes())?;
                    buf.write_all(format.display_symbol(to).as_bytes())?;
                    buf.write_all(b"\n")?;
                }
            }
        }

        buf.flush()?;
        Ok(())
    }
}
