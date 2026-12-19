use crate::{Result, Service, ServiceError};
use serde::Serialize;
use udm_rules::{Verified, verify};
use udm_store::InstalledRules;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RulesInfo {
    pub id: String,
    pub name: String,
    pub version: u32,
    pub sites: Vec<String>,
    pub publisher_key: String,
    pub enabled: bool,
}
fn info(v: &Verified, enabled: bool) -> RulesInfo {
    RulesInfo {
        id: v.payload.id.clone(),
        name: v.payload.name.clone(),
        version: v.payload.version,
        sites: v.sites(),
        publisher_key: v.publisher_key.clone(),
        enabled,
    }
}
fn invalid(e: udm_rules::RulesError) -> ServiceError {
    ServiceError::Invalid(e.to_string())
}

impl Service {
    /// Checks a file and says what it would do, without installing it.
    pub fn inspect_rules(&self, file: &[u8]) -> Result<RulesInfo> {
        Ok(info(&self.check_rules(file)?, false))
    }
    fn check_rules(&self, file: &[u8]) -> Result<Verified> {
        let v = verify(file).map_err(invalid)?;
        if let Some(old) = self.store().installed_rules()?.into_iter().find(|r| r.id == v.payload.id) {
            v.check_update(&old.publisher_key, old.version).map_err(invalid)?;
        }
        Ok(v)
    }
    /// Call this only after the user agreed to what `inspect_rules` showed.
    pub fn install_rules(&self, file: &[u8]) -> Result<()> {
        let v = self.check_rules(file)?;
        let package = String::from_utf8(file.to_vec()).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        Ok(self.store().save_rules(&InstalledRules {
            id: v.payload.id,
            version: v.payload.version,
            publisher_key: v.publisher_key,
            sha256: v.sha256,
            enabled: true,
            package,
        })?)
    }
    pub fn rules(&self) -> Result<Vec<RulesInfo>> {
        Ok(self.load_rules()?.iter().map(|(v, on)| info(v, *on)).collect())
    }
    /// Signatures are checked on every load, so changed data is not used.
    fn load_rules(&self) -> Result<Vec<(Verified, bool)>> {
        let all = self.store().installed_rules()?;
        Ok(all
            .into_iter()
            .filter_map(|r| {
                let v = verify(r.package.as_bytes()).ok()?;
                (v.sha256 == r.sha256 && v.publisher_key == r.publisher_key).then_some((v, r.enabled))
            })
            .collect())
    }
    pub(crate) fn apply_rules(&self, url: &str) -> Result<Option<String>> {
        let Ok(url) = url::Url::parse(url) else { return Ok(None) };
        Ok(self.load_rules()?.iter().filter(|r| r.1).find_map(|(v, _)| v.apply(&url)).map(Into::into))
    }
}
