use crate::{Result, Service, ServiceError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use udm_assist::{AssistError, CLAUDE_MODEL, DataClass, Feature, Provider, ProviderKind, ask, local_endpoint, secrets};
use udm_core::DownloadId;
pub use udm_store::AiProvider;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Help {
    Ok {
        suggestion: String,
    },
    /// Nothing was sent.
    ConsentRequired {
        missing: DataClass,
    },
    Off,
    Failed {
        message: String,
    },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewProvider {
    pub kind: ProviderKind,
    pub model: String,
    pub endpoint: Option<String>,
    pub api_key: Option<String>,
}

fn invalid(e: AssistError) -> ServiceError {
    ServiceError::Invalid(e.to_string())
}

impl Service {
    /// One provider at a time keeps it clear where data goes.
    pub fn set_provider(&self, n: NewProvider) -> Result<()> {
        let model = n.model.trim().to_string();
        let (kind, name, endpoint, secret) = match n.kind {
            ProviderKind::Local => {
                let p = Provider { kind: n.kind, endpoint: n.endpoint.clone(), model: model.clone() };
                local_endpoint(&p).map_err(invalid)?;
                if model.is_empty() {
                    return Err(ServiceError::Invalid("Enter the name of a local model.".into()));
                }
                ("local", "Ollama", n.endpoint, None)
            }
            ProviderKind::Remote => {
                let key = n.api_key.filter(|k| !k.trim().is_empty()).ok_or_else(|| invalid(AssistError::MissingKey))?;
                ("remote", "Claude", None, Some(key))
            }
        };
        self.remove_provider()?;
        let secret_ref = secret.as_ref().map(|_| "claude-api-key");
        if let (Some(r), Some(s)) = (secret_ref, &secret) {
            secrets::save(r, s.trim()).map_err(invalid)?;
        }
        let model = if model.is_empty() { CLAUDE_MODEL.into() } else { model };
        self.store().add_ai_provider(kind, name, endpoint.as_deref(), &model, secret_ref)?;
        Ok(())
    }
    pub fn provider(&self) -> Result<Option<AiProvider>> {
        Ok(self.store().ai_providers()?.into_iter().next())
    }
    /// Also deletes the saved key and every permission.
    pub fn remove_provider(&self) -> Result<()> {
        let all = self.store().ai_providers()?;
        for p in all {
            if let Some(r) = &p.secret_ref {
                secrets::remove(r);
            }
            self.store().remove_ai_provider(p.id)?;
        }
        Ok(())
    }
    pub fn allow_data(&self, class: DataClass, allowed: bool) -> Result<()> {
        let p = self.provider()?.ok_or(ServiceError::NotFound)?;
        Ok(self.store().set_ai_consent(p.id, class.as_str(), allowed)?)
    }

    pub async fn explain_failure(&self, id: DownloadId) -> Result<Help> {
        let v = self.get(id)?;
        let code = v.error_code.ok_or(ServiceError::WrongState)?;
        let data = BTreeMap::from([(DataClass::ErrorCode, code), (DataClass::Host, v.site)]);
        self.help(Feature::ExplainFailure, data).await
    }
    pub async fn suggest_name(&self, name: &str) -> Result<Help> {
        let h = self.help(Feature::SuggestFilename, BTreeMap::from([(DataClass::Filename, name.to_string())])).await?;
        Ok(match h {
            Help::Ok { suggestion } => {
                let safe = udm_core::names::safe_file_name(suggestion.lines().next().unwrap_or_default());
                let ext = |s: &str| s.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
                // A changed extension could make a document look like a program.
                if ext(&safe) == ext(name) {
                    Help::Ok { suggestion: safe }
                } else {
                    Help::Failed { message: AssistError::BadAnswer.to_string() }
                }
            }
            other => other,
        })
    }

    async fn help(&self, feature: Feature, mut data: BTreeMap<DataClass, String>) -> Result<Help> {
        let Some(p) = self.provider()? else { return Ok(Help::Off) };
        // Data that is not allowed is removed before anything is sent.
        data.retain(|c, _| p.allowed.iter().any(|a| a == c.as_str()));
        if !data.contains_key(&feature.needs()) {
            return Ok(Help::ConsentRequired { missing: feature.needs() });
        }
        let kind = if p.kind == "local" { ProviderKind::Local } else { ProviderKind::Remote };
        let key = p.secret_ref.as_deref().and_then(|r| secrets::load(r).ok());
        let target = Provider { kind, endpoint: p.endpoint, model: p.model };
        let answer = ask(&target, key, feature, &data).await;
        let classes: Vec<_> = data.keys().map(|c| c.as_str()).collect();
        self.store().log_ai_request(
            p.id,
            feature.as_str(),
            &classes.join(","),
            if answer.is_ok() { "ok" } else { "failed" },
        )?;
        Ok(match answer {
            Ok(suggestion) => Help::Ok { suggestion },
            Err(e) => Help::Failed { message: e.to_string() },
        })
    }
}
