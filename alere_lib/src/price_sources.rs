use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
};

#[derive(Clone, Copy, Eq, PartialEq, Debug, Hash)]
pub struct PriceSourceId(u8);

impl PriceSourceId {
    #[must_use]
    pub fn as_u8(self) -> u8 {
        self.0
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
pub enum PriceSourceFrom {
    // The price was computed from a transaction
    Transaction,

    // Computing using a turnkey
    Turnkey,

    // The price was downloaded from an external price source
    External(PriceSourceId),
}

#[derive(Clone, Debug)]
pub struct PriceSource(Arc<RwLock<PriceSourceDetails>>);

impl PriceSource {
    #[must_use]
    pub fn get_name(&self) -> String {
        self.0
            .read()
            .expect("price source lock poisoned")
            .name
            .clone()
    }

    #[must_use]
    pub fn get_id(&self) -> PriceSourceId {
        self.0.read().expect("price source lock poisoned").id
    }
}

#[derive(Default)]
pub struct PriceSourceCollection {
    sources: HashMap<PriceSourceId, PriceSource>,
}

impl PriceSourceCollection {
    pub fn iter(&self) -> impl Iterator<Item = PriceSource> + '_ {
        self.sources.values().cloned()
    }

    pub fn add(&mut self, name: &str) -> PriceSource {
        let id = PriceSourceId(
            self.sources
                .values()
                .map(|s| s.get_id().0)
                .max()
                .unwrap_or(0)
                + 1,
        );
        let s = PriceSource(Arc::new(RwLock::new(PriceSourceDetails {
            id,
            name: name.to_string(),
        })));
        self.sources.insert(id, s.clone());
        s
    }
}

#[derive(Debug)]
struct PriceSourceDetails {
    id: PriceSourceId, // unique persistent id
    name: String,
}
