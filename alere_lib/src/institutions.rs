use std::sync::{Arc, RwLock};

#[derive(Default)]
pub struct InstitutionCollection {
    insts: Vec<Institution>,
}

impl InstitutionCollection {
    pub fn add(
        &mut self,
        name: &str,
        manager: Option<&str>,
        street: Option<&str>,
        zip: Option<&str>,
        city: Option<&str>,
        phone: Option<&str>,
    ) -> Institution {
        let inst = Institution(Arc::new(RwLock::new(InstitutionDetails {
            name: name.into(),
            _manager: manager.map(|s| s.into()),
            _street: street.map(|s| s.into()),
            _zip: zip.map(|s| s.into()),
            _city: city.map(|s| s.into()),
            _phone: phone.map(|s| s.into()),
            icon: None,
            bic: None,
            url: None,
        })));
        self.insts.push(inst.clone());
        inst
    }

    pub fn iter(&self) -> impl Iterator<Item = &Institution> {
        self.insts.iter()
    }
}

#[derive(Clone, Debug)]
pub struct Institution(Arc<RwLock<InstitutionDetails>>);

impl Institution {
    #[must_use]
    pub fn set_icon(self, icon: String) -> Self {
        self.0.write().expect("institution lock poisoned").icon = Some(icon);
        self
    }

    #[must_use]
    pub fn cmp_name(&self, right: &Institution) -> std::cmp::Ordering {
        self.get_name().cmp(&right.get_name())
    }

    pub fn set_bic(&mut self, bic: &str) {
        self.0.write().expect("institution lock poisoned").bic =
            Some(bic.to_string());
    }

    pub fn set_url(&mut self, url: &str) {
        self.0.write().expect("institution lock poisoned").url =
            Some(url.to_string());
    }

    #[must_use]
    pub fn get_name(&self) -> String {
        self.0
            .read()
            .expect("institution lock poisoned")
            .name
            .clone()
    }

    #[must_use]
    pub fn get_icon(&self) -> String {
        self.0
            .read()
            .expect("institution lock poisoned")
            .icon
            .clone()
            .unwrap_or_default()
    }
}

impl PartialEq for Institution {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Institution {}

#[derive(Debug)]
pub struct InstitutionDetails {
    name: String, // Display name
    _manager: Option<String>,
    _street: Option<String>,
    _zip: Option<String>,
    _city: Option<String>,
    _phone: Option<String>,
    icon: Option<String>, // URL to the icon
    bic: Option<String>,
    url: Option<String>,
}
