// use std::collections::HashMap;
use std::sync::{Arc, RwLock};

/// Who money was paid to, or who paid you money
#[derive(Clone, Debug)]
pub struct Payee(Arc<RwLock<PayeeDetails>>);

impl Payee {
    #[must_use]
    pub fn get_name(&self) -> String {
        self.0.read().expect("payee lock poisoned").name.clone()
    }
}

#[derive(Default)]
pub struct PayeeCollection {
    payees: Vec<Payee>,
}

impl PayeeCollection {
    pub fn add(&mut self, name: &str) -> Payee {
        let p = Payee(Arc::new(RwLock::new(PayeeDetails {
            name: name.to_string(),
        })));
        self.payees.push(p.clone());
        p
    }
}

#[derive(Debug, PartialEq)]
struct PayeeDetails {
    name: String,
}
