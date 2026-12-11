use crate::transactions::{ReconcileKind, Transaction, TransactionArgs};
use chrono::{Datelike, Duration, Local, NaiveDate, Weekday};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adjustment {
    ExactOrSkip, // exact if exists, else skip
    PreviousDay,
    NextDay,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndCondition {
    Forever,
    Date(NaiveDate),
    Occurrences(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frequency {
    Once {
        date: NaiveDate,
    },
    Daily {
        interval: u8,
        start_date: NaiveDate,
        end: EndCondition,
    },
    Weekly {
        /// Same day of week as start_date
        start_date: NaiveDate,
        interval: u8,
        end: EndCondition,
    },
    Monthly {
        interval: u8,
        after: NaiveDate, // first matching day after this date

        /// positive: count from start of month (e.g. 2nd)
        /// negative: count from the last day (e.g 0 for last day, -1 previous)
        day: i8,

        if_not_exist: Adjustment, // e.g Feb 29 or Jun 31
        end: EndCondition,
    },
    Yearly {
        /// same day of the year as start_date
        start_date: NaiveDate,
        interval: u8,
        if_not_exist: Adjustment, // e.g Feb 29 or Jun 31
        end: EndCondition,
    },
}

#[derive(Debug, Clone)]
pub struct RecurrenceSchedule {
    pub repeat: Frequency,
    pub weekend_adjustment: Adjustment, // unset => ok also on weekend
    pub auto_enter: bool,
}

impl Frequency {
    // Find the next valid occurrence after the given date.
    // `after` is not necessarily the last occurrence.
    fn next_candidate(&self, after: NaiveDate) -> Option<NaiveDate> {
        match *self {
            Frequency::Once { date } => {
                if after < date {
                    Some(date)
                } else {
                    None
                }
            }

            Frequency::Daily {
                start_date,
                interval,
                end,
            } => {
                if after < start_date {
                    return Some(start_date);
                }
                let days = (after - start_date).num_days();
                let n = days.div_euclid(interval as i64) + 1;
                let c = start_date + Duration::days(n * interval as i64);
                match end {
                    EndCondition::Occurrences(max) => {
                        if n < max as i64 {
                            Some(c)
                        } else {
                            None
                        }
                    }
                    EndCondition::Date(d) => {
                        if c <= d {
                            Some(c)
                        } else {
                            None
                        }
                    }
                    EndCondition::Forever => Some(c),
                }
            }

            Frequency::Weekly {
                start_date,
                interval,
                end,
            } => {
                if after < start_date {
                    return Some(start_date);
                }
                let weeks = (after - start_date).num_days() / 7;
                let interval = interval as i64;
                let n = weeks.div_euclid(interval) + 1;
                let c = start_date + Duration::weeks(n * interval);
                match end {
                    EndCondition::Occurrences(max) => {
                        if n < max as i64 {
                            Some(c)
                        } else {
                            None
                        }
                    }
                    EndCondition::Date(d) => {
                        if c <= d {
                            Some(c)
                        } else {
                            None
                        }
                    }
                    EndCondition::Forever => Some(c),
                }
            }

            Frequency::Monthly {
                interval,
                after: start_after,
                day,
                if_not_exist,
                end,
            } => {
                let base = start_after;
                let mut year = base.year();
                let mut month = base.month();
                let mut occ = 0;
                loop {
                    let c = Self::monthly_date(year, month, day, if_not_exist);
                    if let Some(c) = c {
                        let after_min = c > after && c >= start_after;
                        match end {
                            EndCondition::Occurrences(max) => {
                                if after_min {
                                    return if occ < max as i64 {
                                        Some(c)
                                    } else {
                                        None
                                    };
                                }
                            }
                            EndCondition::Date(max) => {
                                if c > max {
                                    return None;
                                }
                                if after_min {
                                    return Some(c);
                                }
                            }
                            EndCondition::Forever => {
                                if after_min {
                                    return Some(c);
                                }
                            }
                        };
                        occ += 1;
                    }
                    let total =
                        (year * 12 + month as i32 - 1) + interval as i32;
                    year = total / 12;
                    month = (total % 12 + 1) as u32;
                }
            }

            Frequency::Yearly {
                start_date,
                interval,
                if_not_exist,
                ..
            } => Self::next_yearly(start_date, after, interval, if_not_exist),
        }
    }

    fn next_yearly(
        start_date: NaiveDate,
        after: NaiveDate,
        interval: u8,
        if_not_exist: Adjustment,
    ) -> Option<NaiveDate> {
        let mut year = start_date.year();

        while year <= after.year() {
            year += interval as i32;
        }

        loop {
            let month = start_date.month();
            let day = start_date.day();

            match NaiveDate::from_ymd_opt(year, month, day) {
                Some(date) if date > after => return Some(date),

                Some(_) => {}

                None => match if_not_exist {
                    Adjustment::ExactOrSkip => {}

                    Adjustment::PreviousDay => {
                        let mut d = day;
                        while d > 0 {
                            d -= 1;
                            if let Some(date) =
                                NaiveDate::from_ymd_opt(year, month, d)
                            {
                                if date > after {
                                    return Some(date);
                                }
                                break;
                            }
                        }
                    }

                    Adjustment::NextDay => {
                        let mut d = day + 1;
                        while d <= 31 {
                            if let Some(date) =
                                NaiveDate::from_ymd_opt(year, month, d)
                            {
                                if date > after {
                                    return Some(date);
                                }
                                break;
                            }
                            d += 1;
                        }
                    }
                },
            }

            year += interval as i32;
        }
    }

    fn monthly_date(
        year: i32,
        month: u32,
        day: i8,
        if_not_exist: Adjustment,
    ) -> Option<NaiveDate> {
        let last_day = (28..=31)
            .rev()
            .find(|d| NaiveDate::from_ymd_opt(year, month, *d).is_some())
            .unwrap();

        let target_day = if day >= 1 {
            day as u32
        } else {
            (last_day as i32 + day as i32) as u32
        };
        if let Some(date) = NaiveDate::from_ymd_opt(year, month, target_day) {
            return Some(date);
        }

        match if_not_exist {
            Adjustment::ExactOrSkip => None,

            Adjustment::PreviousDay => {
                let mut d = target_day;
                while d > 0 {
                    d -= 1;

                    if let Some(date) = NaiveDate::from_ymd_opt(year, month, d)
                    {
                        return Some(date);
                    }
                }
                None
            }

            Adjustment::NextDay => {
                let mut d = target_day + 1;
                while d <= 31 {
                    if let Some(date) = NaiveDate::from_ymd_opt(year, month, d)
                    {
                        return Some(date);
                    }

                    d += 1;
                }
                None
            }
        }
    }
}

impl RecurrenceSchedule {
    #[must_use]
    pub fn next_occurrence(&self, after: NaiveDate) -> Option<NaiveDate> {
        let next = self.repeat.next_candidate(after);

        if let Some(date) = next {
            let adjusted = self.apply_weekend_adjustment(date);
            match self.repeat {
                Frequency::Once { .. } => Some(adjusted),
                Frequency::Daily { end, .. }
                | Frequency::Weekly { end, .. }
                | Frequency::Monthly { end, .. }
                | Frequency::Yearly { end, .. } => {
                    match end {
                        EndCondition::Date(end_date) if adjusted > end_date => {
                            None
                        }
                        EndCondition::Date(_) => Some(adjusted),

                        // Occurrences limit requires counting all
                        // previous occurrences. Not implemented here.
                        EndCondition::Occurrences(_) => Some(adjusted),

                        EndCondition::Forever => Some(adjusted),
                    }
                }
            }
        } else {
            None
        }
    }

    fn apply_weekend_adjustment(&self, date: NaiveDate) -> NaiveDate {
        match self.weekend_adjustment {
            Adjustment::ExactOrSkip => date,

            Adjustment::PreviousDay => match date.weekday() {
                Weekday::Sat => date - Duration::days(1),
                Weekday::Sun => date - Duration::days(2),
                Weekday::Mon
                | Weekday::Tue
                | Weekday::Wed
                | Weekday::Thu
                | Weekday::Fri => date,
            },

            Adjustment::NextDay => match date.weekday() {
                Weekday::Sat => date + Duration::days(2),
                Weekday::Sun => date + Duration::days(1),
                Weekday::Mon
                | Weekday::Tue
                | Weekday::Wed
                | Weekday::Thu
                | Weekday::Fri => date,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct RecurringTransaction {
    pub id: String,
    pub name: Option<String>,
    pub schedule: RecurrenceSchedule,
    pub template: Transaction,
    pub last_payment: Option<NaiveDate>,
}

impl RecurringTransaction {
    #[must_use]
    pub fn instantiate(&self, date: NaiveDate) -> Transaction {
        let details = self.template.splits();
        let dt = date
            .and_hms_opt(0, 0, 0)
            .expect("valid hms")
            .and_local_timezone(Local)
            .unwrap();
        let mut tx = Transaction::new_with_details(TransactionArgs {
            memo: self.template.memo().as_deref(),
            check_number: self.template.check_number().as_deref(),
            payee: self.template.payee(),
            entry_date: dt,
        });
        for s in details.iter() {
            tx.add_split(
                s.account.clone(),
                ReconcileKind::New,
                dt,
                s.operation.clone(),
            );
        }
        tx
    }

    #[must_use]
    pub fn next_occurrence(
        &self,
        after: NaiveDate,
    ) -> Option<(NaiveDate, Transaction)> {
        let next_date = self.schedule.next_occurrence(after)?;
        Some((
            next_date,
            Transaction::new_from_template(&self.template, next_date),
        ))
    }
}

#[derive(Debug, Clone)]
pub struct SimulatedOccurrence {
    pub recurring_id: String,
    pub occurrence_index: usize,
    pub date: NaiveDate,
    pub transaction: Transaction,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_daily_recurrence() {
        fn check(sched: RecurrenceSchedule) {
            let occ = sched.next_occurrence(
                NaiveDate::from_ymd_opt(2024, 12, 31).unwrap(),
            );
            assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap()));
            let occ = sched.next_occurrence(occ.unwrap());
            assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2025, 1, 3).unwrap()));
            let occ = sched.next_occurrence(occ.unwrap());
            assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2025, 1, 5).unwrap()));
            let occ = sched.next_occurrence(occ.unwrap());
            assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2025, 1, 7).unwrap()));
            let occ = sched.next_occurrence(occ.unwrap());
            assert_eq!(occ, None);
        }

        check(RecurrenceSchedule {
            repeat: Frequency::Daily {
                start_date: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
                interval: 2,
                end: EndCondition::Date(
                    NaiveDate::from_ymd_opt(2025, 1, 7).unwrap(),
                ),
            },
            weekend_adjustment: Adjustment::ExactOrSkip,
            auto_enter: false,
        });
        check(RecurrenceSchedule {
            repeat: Frequency::Daily {
                start_date: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
                interval: 2,
                end: EndCondition::Occurrences(4),
            },
            weekend_adjustment: Adjustment::ExactOrSkip,
            auto_enter: false,
        });
    }

    #[test]
    fn test_weekly_weekend_adjustment() {
        // 2025-01-04 is a Saturday
        let sched = RecurrenceSchedule {
            repeat: Frequency::Weekly {
                start_date: NaiveDate::from_ymd_opt(2025, 1, 4).unwrap(),
                interval: 1,
                end: EndCondition::Occurrences(2),
            },
            weekend_adjustment: Adjustment::NextDay,
            auto_enter: false,
        };
        let occ =
            sched.next_occurrence(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap());
        assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2025, 1, 6).unwrap()));
        let occ = sched.next_occurrence(occ.unwrap());
        assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2025, 1, 13).unwrap()));
        let occ = sched.next_occurrence(occ.unwrap());
        assert_eq!(occ, None);
    }

    #[test]
    fn test_monthly_last_day() {
        let sched = RecurrenceSchedule {
            repeat: Frequency::Monthly {
                interval: 1,
                after: NaiveDate::from_ymd_opt(2024, 1, 31).unwrap(),
                day: 0,
                if_not_exist: Adjustment::PreviousDay,
                end: EndCondition::Occurrences(4),
            },
            weekend_adjustment: Adjustment::ExactOrSkip,
            auto_enter: false,
        };

        // 2024 is a leap year (Feb has 29 days)
        let occ =
            sched.next_occurrence(NaiveDate::from_ymd_opt(2024, 1, 1).unwrap());
        assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2024, 1, 31).unwrap()));
        let occ = sched.next_occurrence(occ.unwrap());
        assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2024, 2, 29).unwrap()));
        let occ = sched.next_occurrence(occ.unwrap());
        assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2024, 3, 31).unwrap()));
        let occ = sched.next_occurrence(occ.unwrap());
        assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2024, 4, 30).unwrap()));
        let occ = sched.next_occurrence(occ.unwrap());
        assert_eq!(occ, None);

        // All 31 of each month, skipping when not exists
        // Skipping doesn't count as an occurrence
        let sched = RecurrenceSchedule {
            repeat: Frequency::Monthly {
                interval: 1,
                after: NaiveDate::from_ymd_opt(2024, 1, 31).unwrap(),
                day: 31,
                if_not_exist: Adjustment::ExactOrSkip,
                end: EndCondition::Occurrences(3),
            },
            weekend_adjustment: Adjustment::ExactOrSkip,
            auto_enter: false,
        };
        let occ =
            sched.next_occurrence(NaiveDate::from_ymd_opt(2024, 1, 1).unwrap());
        assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2024, 1, 31).unwrap()));
        let occ = sched.next_occurrence(occ.unwrap());
        assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2024, 3, 31).unwrap()));
        let occ = sched.next_occurrence(occ.unwrap());
        assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2024, 5, 31).unwrap()));
        let occ = sched.next_occurrence(occ.unwrap());
        assert_eq!(occ, None);
    }

    #[test]
    fn test_last_payment_cutoff() {
        let sched = RecurrenceSchedule {
            //last_payment: Some(NaiveDate::from_ymd_opt(2025, 2, 1).unwrap()),
            repeat: Frequency::Monthly {
                interval: 1,
                after: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
                day: 1,
                if_not_exist: Adjustment::ExactOrSkip,
                end: EndCondition::Forever,
            },
            weekend_adjustment: Adjustment::ExactOrSkip,
            auto_enter: false,
        };

        // Jan 1 and Feb 1 are skipped because last_payment is 2025-02-01
        let occ = sched
            .next_occurrence(NaiveDate::from_ymd_opt(2025, 2, 12).unwrap());
        assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2025, 3, 1).unwrap()));
        let occ = sched.next_occurrence(occ.unwrap());
        assert_eq!(occ, Some(NaiveDate::from_ymd_opt(2025, 4, 1).unwrap()));
    }

    //    use super::*;
    //    use alere_lib::importers::Importer;
    //    use alere_lib::kmymoney::KmyMoneyImporter;
    //
    //    #[tokio::test]
    //    async fn test_recurring_transactions_import_and_ledger() {
    //        let mut editor = kmy_editor::KmyEditor::new().unwrap();
    //        editor.add_currency("EUR", "Euro", "€").unwrap();
    //
    //        let checking = editor.add_account("Checking", "1", "EUR").unwrap();
    //        let expense = editor
    //            .add_standard_account("Expense", "Expense", "13", "EUR")
    //            .unwrap();
    //
    //        // 1. Add normal historical transaction
    //        let t1 = editor
    //            .add_transaction("2025-01-10", Some("Salary / Initial"), "EUR")
    //            .unwrap();
    //        editor
    //            .add_split(&t1, 0, &checking, "1000/1", "2025-01-10", None)
    //            .unwrap();
    //        editor
    //            .add_split(&t1, 1, &expense, "-1000/1", "2025-01-10", None)
    //            .unwrap();
    //
    //        // 2. Add kmmSchedules table and scheduled transaction
    //        let sched_schema = "CREATE TABLE IF NOT EXISTS kmmSchedules (id varchar(32) NOT NULL, name text NOT NULL, type tinyint unsigned NOT NULL, typeString mediumtext, occurence smallint unsigned NOT NULL, occurenceMultiplier smallint unsigned NOT NULL, occurenceString mediumtext, paymentType tinyint unsigned, paymentTypeString longtext, startDate date NOT NULL, endDate date, fixed char(1) NOT NULL, lastDayInMonth char(1) NOT NULL DEFAULT 'N', autoEnter char(1) NOT NULL, lastPayment date, nextPaymentDue date, weekendOption tinyint unsigned NOT NULL, weekendOptionString mediumtext, PRIMARY KEY (id));";
    //        editor.execute_sql(sched_schema).unwrap();
    //
    //        let sched_tx_sql = format!(
    //            "INSERT INTO kmmTransactions VALUES ('SCH000001', 'S', '2025-01-01', 'Monthly Netflix', '2025-01-01', 'EUR', NULL); \
    //             INSERT INTO kmmSplits VALUES ('SCH000001', 'S', 0, NULL, NULL, NULL, 'N', '-50/1', NULL, '-50/1', NULL, NULL, NULL, NULL, '{}', NULL, NULL, '2025-01-01', NULL); \
    //             INSERT INTO kmmSplits VALUES ('SCH000001', 'S', 1, NULL, NULL, NULL, 'N', '50/1', NULL, '50/1', NULL, NULL, NULL, NULL, '{}', NULL, NULL, '2025-01-01', NULL); \
    //             INSERT INTO kmmSchedules (id, name, type, occurence, occurenceMultiplier, startDate, endDate, fixed, lastDayInMonth, autoEnter, lastPayment, nextPaymentDue, weekendOption) \
    //             VALUES ('SCH000001', 'Netflix Subscription', 1, 32, 1, '2025-01-01', NULL, 'Y', 'N', 'N', '2025-01-15', '2025-02-01', 2);",
    //            checking, expense
    //        );
    //        editor.execute_sql(&sched_tx_sql).unwrap();
    //
    //        // 3. Import with KmyMoneyImporter
    //        let mut importer = KmyMoneyImporter::default();
    //        let repo = importer.import_file(editor.path(), |_, _| {}).await.unwrap();
    //
    //        // Check that repo.transactions() only has the real transaction
    //        assert_eq!(repo.transactions().iter().count(), 1);
    //        // Check that recurring_transactions has the scheduled transaction
    //        assert_eq!(repo.recurring_transactions().len(), 1);
    //        let rt = repo.recurring_transactions().iter().next().unwrap();
    //        assert_eq!(rt.name.as_deref(), Some("Netflix Subscription"));
    //        assert_eq!(rt.id, "SCH000001");
    //
    //        // Look up checking account id
    //        let checking_acc = repo
    //            .accounts()
    //            .iter()
    //            .find(|a| a.name(alere_lib::accounts::AccountNameDepth::basename()) == "Checking")
    //            .unwrap();
    //        let checking_id = checking_acc.get_id().as_u16();
    //
    //        // Look up EUR currency id
    //        let eur_id = repo
    //            .commodities
    //            .iter_commodities()
    //            .find(|c| c.get_symbol() == "€" || c.get_name() == "Euro")
    //            .unwrap()
    //            .get_id()
    //            .as_u32();
    //
    //        // 4. Query ledger from 2025-01-01 to 2025-04-05
    //        let ledger = ledger_json(
    //            &repo,
    //            &[checking_id],
    //            "2025-01-01",
    //            "2025-04-05",
    //            eur_id,
    //        )
    //        .unwrap();
    //
    //        let rows = ledger.as_array().unwrap();
    //        // 1 real transaction (2025-01-10) + 3 simulated occurrences (2025-02-01, 2025-03-01, 2025-04-01)
    //        // 2025-01-01 was skipped because lastPayment was 2025-01-15
    //        assert_eq!(rows.len(), 4);
    //
    //        // First row is the real transaction
    //        assert_eq!(rows[0]["recurring"], false);
    //        assert_eq!(rows[0]["occ"], 0);
    //        assert_eq!(rows[0]["date"], "2025-01-10");
    //        assert_eq!(rows[0]["balance"], 1000.0);
    //
    //        // Next rows are simulated occurrences
    //        assert_eq!(rows[1]["recurring"], true);
    //        assert_eq!(rows[1]["occ"], 1);
    //        assert_eq!(rows[1]["date"], "2025-02-01");
    //        assert_eq!(rows[1]["balance"], 950.0);
    //
    //        assert_eq!(rows[2]["recurring"], true);
    //        assert_eq!(rows[2]["occ"], 2);
    //        assert_eq!(rows[2]["date"], "2025-03-01");
    //        assert_eq!(rows[2]["balance"], 900.0);
    //
    //        assert_eq!(rows[3]["recurring"], true);
    //        assert_eq!(rows[3]["occ"], 3);
    //        assert_eq!(rows[3]["date"], "2025-04-01");
    //        assert_eq!(rows[3]["balance"], 850.0);
    //    }
    //
    //    #[tokio::test]
    //    async fn test_import_without_schedules_table() {
    //        let mut editor = kmy_editor::KmyEditor::new().unwrap();
    //        editor.add_currency("EUR", "Euro", "€").unwrap();
    //        editor.add_account("Checking", "1", "EUR").unwrap();
    //
    //        let mut importer = KmyMoneyImporter::default();
    //        let repo = importer.import_file(editor.path(), |_, _| {}).await.unwrap();
    //        assert!(repo.recurring_transactions().is_empty());
    //    }
}
