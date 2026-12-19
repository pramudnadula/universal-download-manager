//! The app's only database. Every change goes through this type, so there is one
//! writer. Passwords, cookies and keys are never stored here.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use udm_core::{DownloadId, DownloadKind, DownloadState, Part, Validator, policy::Verdict};

const MIGRATIONS: &[&str] = &[include_str!("../migrations/0001_initial.sql")];

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sql(#[from] rusqlite::Error),
    #[error("this data was saved by a newer version of the app")]
    TooNew,
    #[error("saved data is not valid: {0}")]
    Invalid(String),
}
pub type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, Clone)]
pub struct NewDownload {
    pub id: DownloadId,
    pub request_key: Option<String>,
    pub kind: DownloadKind,
    pub state: DownloadState,
    pub name: String,
    pub destination_id: i64,
    pub url: String,
    pub page_origin: Option<String>,
    pub private_ok: bool,
}

#[derive(Debug, Clone)]
pub struct Download {
    pub id: DownloadId,
    pub kind: DownloadKind,
    pub state: DownloadState,
    pub name: String,
    pub destination_id: i64,
    pub folder: PathBuf,
    pub relative_path: String,
    pub priority: i64,
    pub total: Option<u64>,
    pub durable: u64,
    pub error_code: Option<String>,
    pub error_detail: Option<String>,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    pub revision: i64,
    pub url: String,
    pub page_origin: Option<String>,
    pub private_ok: bool,
    pub validator: Option<Validator>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Destination {
    pub id: i64,
    pub label: String,
    pub path: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    pub id: i64,
    pub name: String,
    /// Bit 0 is Monday.
    pub days_mask: u8,
    pub start_minute: u16,
    pub end_minute: u16,
    pub speed_limit_bps: Option<u64>,
    pub enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    pub id: i64,
    pub path: String,
    pub size_bytes: u64,
    pub media_kind: String,
    pub title: Option<String>,
    pub category: Option<String>,
    pub missing: bool,
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryRule {
    pub category: String,
    pub destination_id: Option<i64>,
    pub field: String,
    pub pattern: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProvider {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub endpoint: Option<String>,
    pub model: String,
    #[serde(skip)]
    pub secret_ref: Option<String>,
    /// Kinds of data the user allowed this provider to see.
    pub allowed: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct InstalledRules {
    pub id: String,
    pub version: u32,
    pub publisher_key: String,
    pub sha256: [u8; 32],
    pub enabled: bool,
    pub package: String,
}

pub struct Store {
    db: Connection,
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::prepare(Connection::open(path)?)
    }
    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut db: Connection) -> Result<Self> {
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "FULL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        let version: usize = db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
        if version > MIGRATIONS.len() {
            return Err(StoreError::TooNew);
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
            let tx = db.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
        }
        Ok(Self { db })
    }

    // Downloads

    pub fn add(&mut self, d: &NewDownload) -> Result<()> {
        let tx = self.db.transaction()?;
        // The table knows only the first three kinds, so this one has a note.
        let site = d.kind == DownloadKind::Site;
        let kind = if site { DownloadKind::File } else { d.kind };
        if site {
            tx.execute("INSERT INTO setting(key,value_json) VALUES('site.'||?1,'true')", [d.id.to_string()])?;
        }
        tx.execute(
            "INSERT INTO download(id,request_key,kind,state,display_name,destination_id,relative_path,position,engine,created_at)
             VALUES(?1,?2,?3,?4,?5,?6,?5,(SELECT coalesce(max(position),0)+1 FROM download),'native-http',?7)",
            params![d.id.to_string(), d.request_key, kind.as_str(), d.state.as_str(), d.name, d.destination_id, now_ms()],
        )?;
        tx.execute(
            "INSERT INTO download_source(download_id,url,page_origin,private_ok) VALUES(?1,?2,?3,?4)",
            params![d.id.to_string(), d.url, d.page_origin, d.private_ok],
        )?;
        event(&tx, d.id, "created", None)?;
        tx.commit()?;
        Ok(())
    }

    pub fn by_request_key(&self, key: &str) -> Result<Option<DownloadId>> {
        let id: Option<String> =
            self.db.query_row("SELECT id FROM download WHERE request_key=?1", [key], |r| r.get(0)).optional()?;
        id.map(|s| s.parse().map_err(|_| StoreError::Invalid("id".into()))).transpose()
    }

    /// Says who asked for a download, if it came through the browser.
    pub fn request_key(&self, id: DownloadId) -> Result<Option<String>> {
        let key = self.db.query_row("SELECT request_key FROM download WHERE id=?1", [id.to_string()], |r| r.get(0));
        Ok(key.optional()?.flatten())
    }

    const SELECT: &str = "SELECT d.id,d.kind,d.state,d.display_name,d.destination_id,t.root_path,d.relative_path,
        d.priority,d.total_bytes,d.error_code,d.error_detail,d.created_at,d.finished_at,d.revision,
        s.url,s.page_origin,s.private_ok,s.validator_kind,s.validator,
        (SELECT coalesce(sum(durable_bytes),0) FROM download_part p WHERE p.download_id=d.id),
        EXISTS(SELECT 1 FROM setting n WHERE n.key='site.'||d.id)
        FROM download d JOIN destination t ON t.id=d.destination_id JOIN download_source s ON s.download_id=d.id ";

    pub fn get(&self, id: DownloadId) -> Result<Option<Download>> {
        Ok(self.db.query_row(&format!("{} WHERE d.id=?1", Self::SELECT), [id.to_string()], read).optional()?)
    }

    /// Newest first.
    pub fn list(&self) -> Result<Vec<Download>> {
        let mut q = self.db.prepare_cached(&format!("{} ORDER BY d.position DESC", Self::SELECT))?;
        Ok(q.query_map([], read)?.collect::<rusqlite::Result<_>>()?)
    }

    /// The order in which waiting downloads should start.
    pub fn queued(&self) -> Result<Vec<DownloadId>> {
        let mut q =
            self.db.prepare_cached("SELECT id FROM download WHERE state='queued' ORDER BY priority DESC, position")?;
        let ids = q.query_map([], |r| r.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ids.iter().filter_map(|s| s.parse().ok()).collect())
    }

    /// Changes the state only if it is still one of `from`. Returns whether it changed.
    pub fn transition(
        &mut self,
        id: DownloadId,
        from: &[DownloadState],
        to: DownloadState,
        error: Option<(&str, &str)>,
    ) -> Result<bool> {
        let tx = self.db.transaction()?;
        let current: Option<String> =
            tx.query_row("SELECT state FROM download WHERE id=?1", [id.to_string()], |r| r.get(0)).optional()?;
        if !current.is_some_and(|c| from.iter().any(|f| f.as_str() == c)) {
            return Ok(false);
        }
        let now = now_ms();
        tx.execute(
            "UPDATE download SET state=?2, error_code=?3, error_detail=?4, revision=revision+1,
               started_at=CASE WHEN ?2='running' THEN coalesce(started_at,?5) ELSE started_at END,
               finished_at=CASE WHEN ?2 IN ('completed','failed','cancelled') THEN ?5 ELSE NULL END
             WHERE id=?1",
            params![id.to_string(), to.as_str(), error.map(|e| e.0), error.map(|e| e.1), now],
        )?;
        event(&tx, id, to.as_str(), error.map(|e| e.0))?;
        tx.commit()?;
        Ok(true)
    }

    /// After a crash, unfinished work goes back to the queue.
    pub fn recover(&mut self) -> Result<usize> {
        Ok(self.db.execute(
            "UPDATE download SET state='queued', revision=revision+1 WHERE state IN ('checking','running','processing')",
            [],
        )?)
    }

    pub fn save_plan(
        &mut self,
        id: DownloadId,
        total: Option<u64>,
        ranges: bool,
        validator: Option<&Validator>,
        parts: &[Part],
    ) -> Result<()> {
        let key = id.to_string();
        let tx = self.db.transaction()?;
        tx.execute(
            "UPDATE download SET total_bytes=?2, revision=revision+1 WHERE id=?1",
            params![key, total.map(|t| t as i64)],
        )?;
        tx.execute(
            "UPDATE download_source SET supports_range=?2, validator_kind=?3, validator=?4 WHERE download_id=?1",
            params![
                key,
                ranges,
                validator.map(|v| if matches!(v, Validator::Etag(_)) { "etag" } else { "last_modified" }),
                validator.map(Validator::value)
            ],
        )?;
        tx.execute("DELETE FROM download_part WHERE download_id=?1", [&key])?;
        {
            let mut q = tx.prepare(
                "INSERT INTO download_part(download_id,part_index,start_byte,end_byte,durable_bytes) VALUES(?1,?2,?3,?4,?5)",
            )?;
            for p in parts {
                q.execute(params![key, p.index, p.start as i64, p.end.map(|e| e as i64), p.durable as i64])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn save_durable(&self, id: DownloadId, part: u32, durable: u64) -> Result<()> {
        self.db
            .prepare_cached(
                "UPDATE download_part SET durable_bytes=?3 WHERE download_id=?1 AND track=0 AND part_index=?2",
            )?
            .execute(params![id.to_string(), part, durable as i64])?;
        Ok(())
    }

    pub fn parts(&self, id: DownloadId) -> Result<Vec<Part>> {
        let mut q = self.db.prepare_cached(
            "SELECT part_index,start_byte,end_byte,durable_bytes FROM download_part WHERE download_id=?1 ORDER BY part_index",
        )?;
        let rows = q.query_map([id.to_string()], |r| {
            Ok(Part {
                index: r.get(0)?,
                start: r.get::<_, i64>(1)? as u64,
                end: r.get::<_, Option<i64>>(2)?.map(|e| e as u64),
                durable: r.get::<_, i64>(3)? as u64,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn clear_parts(&self, id: DownloadId) -> Result<()> {
        self.db.execute("DELETE FROM download_part WHERE download_id=?1", [id.to_string()])?;
        Ok(())
    }

    pub fn set_name(&self, id: DownloadId, name: &str) -> Result<()> {
        self.db.execute(
            "UPDATE download SET display_name=?2, relative_path=?2, revision=revision+1 WHERE id=?1",
            params![id.to_string(), name],
        )?;
        Ok(())
    }

    /// A new link for the same file. The saved validator still has to match.
    pub fn set_url(&self, id: DownloadId, url: &str, private_ok: bool) -> Result<()> {
        self.db.execute(
            "UPDATE download_source SET url=?2, private_ok=?3 WHERE download_id=?1",
            params![id.to_string(), url, private_ok],
        )?;
        Ok(())
    }

    pub fn set_priority(&self, id: DownloadId, priority: i64) -> Result<()> {
        self.db.execute(
            "UPDATE download SET priority=?2, revision=revision+1 WHERE id=?1",
            params![id.to_string(), priority],
        )?;
        Ok(())
    }

    pub fn remove(&self, id: DownloadId) -> Result<()> {
        self.db.execute("DELETE FROM download WHERE id=?1", [id.to_string()])?;
        self.db.execute(
            "DELETE FROM setting WHERE key IN ('name.'||?1, 'height.'||?1, 'pick.'||?1, 'title.'||?1, 'site.'||?1)",
            [id.to_string()],
        )?;
        Ok(())
    }

    /// Records only the site, never the full link.
    pub fn log_verdict(&self, id: Option<DownloadId>, origin: &str, v: &Verdict) -> Result<()> {
        let decision = serde_json::to_value(v.decision).ok().and_then(|d| d.as_str().map(String::from));
        let protection =
            v.protection.and_then(|p| serde_json::to_value(p).ok()).and_then(|p| p.as_str().map(String::from));
        self.db.execute(
            "INSERT INTO policy_verdict(download_id,origin,decision,reason,protection,policy_version,at) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![id.map(|i| i.to_string()), origin, decision, v.reason.code(), protection, v.policy_version, now_ms()],
        )?;
        Ok(())
    }

    // Folders

    pub fn destinations(&self) -> Result<Vec<Destination>> {
        let mut q =
            self.db.prepare("SELECT id,label,root_path,is_default FROM destination ORDER BY is_default DESC, label")?;
        let rows = q.query_map([], |r| {
            Ok(Destination { id: r.get(0)?, label: r.get(1)?, path: r.get(2)?, is_default: r.get(3)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_destination(&mut self, label: &str, path: &str, default: bool) -> Result<i64> {
        let tx = self.db.transaction()?;
        if default {
            tx.execute("UPDATE destination SET is_default=0", [])?;
        }
        let id = tx.query_row(
            "INSERT INTO destination(label,root_path,is_default) VALUES(?1,?2,?3)
             ON CONFLICT(root_path) DO UPDATE SET label=excluded.label, is_default=max(is_default,excluded.is_default) RETURNING id",
            params![label, path, default],
            |r| r.get(0),
        )?;
        tx.commit()?;
        Ok(id)
    }

    // Settings

    pub fn setting<T: serde::de::DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let v: Option<String> =
            self.db.query_row("SELECT value_json FROM setting WHERE key=?1", [key], |r| r.get(0)).optional()?;
        v.map(|v| serde_json::from_str(&v).map_err(|e| StoreError::Invalid(format!("{key}: {e}")))).transpose()
    }
    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        let json = serde_json::to_string(value).map_err(|e| StoreError::Invalid(e.to_string()))?;
        self.db.execute(
            "INSERT INTO setting(key,value_json) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json",
            params![key, json],
        )?;
        Ok(())
    }

    // Categories and library

    pub fn category_rules(&self) -> Result<Vec<CategoryRule>> {
        let mut q = self.db.prepare(
            "SELECT c.name,c.destination_id,r.field,r.pattern FROM category_rule r JOIN category c ON c.id=r.category_id ORDER BY r.position",
        )?;
        let rows = q.query_map([], |r| {
            Ok(CategoryRule { category: r.get(0)?, destination_id: r.get(1)?, field: r.get(2)?, pattern: r.get(3)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Replaces all rules. Categories already used by files are kept.
    pub fn set_category_rules(&mut self, rules: &[CategoryRule]) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM category_rule", [])?;
        for (i, r) in rules.iter().enumerate() {
            let id: i64 = tx.query_row(
                "INSERT INTO category(name,destination_id) VALUES(?1,?2)
                 ON CONFLICT(name) DO UPDATE SET destination_id=excluded.destination_id RETURNING id",
                params![r.category, r.destination_id],
                |r| r.get(0),
            )?;
            tx.execute(
                "INSERT INTO category_rule(category_id,position,field,pattern) VALUES(?1,?2,?3,?4)",
                params![id, i as i64, r.field, r.pattern],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn add_library_item(
        &self,
        id: DownloadId,
        path: &str,
        size: u64,
        media_kind: &str,
        category: Option<&str>,
    ) -> Result<()> {
        self.db.execute(
            "INSERT INTO library_item(download_id,path,size_bytes,media_kind,category_id,category_source,added_at)
             VALUES(?1,?2,?3,?4,(SELECT id FROM category WHERE name=?5),CASE WHEN ?5 IS NULL THEN NULL ELSE 'rule' END,?6)
             ON CONFLICT(path) DO UPDATE SET download_id=excluded.download_id, size_bytes=excluded.size_bytes, missing_since=NULL
             ON CONFLICT(download_id) DO UPDATE SET path=excluded.path, size_bytes=excluded.size_bytes, missing_since=NULL",
            params![id.to_string(), path, size as i64, media_kind, category, now_ms()],
        )?;
        Ok(())
    }

    pub fn library(&self, search: &str) -> Result<Vec<LibraryItem>> {
        let like = format!("%{}%", search.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"));
        let mut q = self.db.prepare(
            "SELECT l.id,l.path,l.size_bytes,l.media_kind,l.title,c.name,l.missing_since IS NOT NULL,l.added_at
             FROM library_item l LEFT JOIN category c ON c.id=l.category_id
             WHERE l.path LIKE ?1 ESCAPE '\\' OR coalesce(l.title,'') LIKE ?1 ESCAPE '\\' ORDER BY l.added_at DESC, l.id DESC",
        )?;
        let rows = q.query_map([like], |r| {
            Ok(LibraryItem {
                id: r.get(0)?,
                path: r.get(1)?,
                size_bytes: r.get::<_, i64>(2)? as u64,
                media_kind: r.get(3)?,
                title: r.get(4)?,
                category: r.get(5)?,
                missing: r.get(6)?,
                added_at: r.get(7)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn set_missing(&self, item: i64, missing: bool) -> Result<()> {
        self.db.execute(
            "UPDATE library_item SET missing_since=CASE WHEN ?2 THEN coalesce(missing_since,?3) ELSE NULL END WHERE id=?1",
            params![item, missing, now_ms()],
        )?;
        Ok(())
    }

    // Schedules

    pub fn schedules(&self) -> Result<Vec<Schedule>> {
        let mut q = self.db.prepare(
            "SELECT id,name,days_mask,start_minute,end_minute,speed_limit_bps,enabled FROM schedule ORDER BY id",
        )?;
        let rows = q.query_map([], |r| {
            Ok(Schedule {
                id: r.get(0)?,
                name: r.get(1)?,
                days_mask: r.get(2)?,
                start_minute: r.get(3)?,
                end_minute: r.get(4)?,
                speed_limit_bps: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
                enabled: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    /// An `id` of zero creates a new schedule.
    pub fn save_schedule(&self, s: &Schedule) -> Result<i64> {
        Ok(self.db.query_row(
            "INSERT INTO schedule(id,name,days_mask,start_minute,end_minute,speed_limit_bps,enabled) VALUES(nullif(?1,0),?2,?3,?4,?5,?6,?7)
             ON CONFLICT(id) DO UPDATE SET name=excluded.name, days_mask=excluded.days_mask, start_minute=excluded.start_minute,
               end_minute=excluded.end_minute, speed_limit_bps=excluded.speed_limit_bps, enabled=excluded.enabled RETURNING id",
            params![s.id, s.name, s.days_mask, s.start_minute, s.end_minute, s.speed_limit_bps.map(|v| v as i64), s.enabled],
            |r| r.get(0),
        )?)
    }
    pub fn delete_schedule(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM schedule WHERE id=?1", [id])?;
        Ok(())
    }
    /// `None` lets the download start at any time.
    pub fn set_download_schedule(&mut self, id: DownloadId, schedule: Option<i64>) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM schedule_download WHERE download_id=?1", [id.to_string()])?;
        if let Some(s) = schedule {
            tx.execute(
                "INSERT INTO schedule_download(schedule_id,download_id) VALUES(?1,?2)",
                params![s, id.to_string()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn download_schedule(&self, id: DownloadId) -> Result<Option<i64>> {
        Ok(self
            .db
            .query_row("SELECT schedule_id FROM schedule_download WHERE download_id=?1", [id.to_string()], |r| r.get(0))
            .optional()?)
    }

    // Browser extensions

    pub fn client_approved(&self, browser: &str, extension: &str) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM paired_client WHERE browser=?1 AND extension_id=?2 AND revoked_at IS NULL)",
            params![browser, extension],
            |r| r.get(0),
        )?)
    }
    pub fn approve_client(&self, browser: &str, extension: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO paired_client(browser,extension_id,approved_at) VALUES(?1,?2,?3)
             ON CONFLICT(browser,extension_id) DO UPDATE SET approved_at=excluded.approved_at, revoked_at=NULL",
            params![browser, extension, now_ms()],
        )?;
        Ok(())
    }
    pub fn revoke_client(&self, browser: &str, extension: &str) -> Result<()> {
        self.db.execute(
            "UPDATE paired_client SET revoked_at=?3 WHERE browser=?1 AND extension_id=?2",
            params![browser, extension, now_ms()],
        )?;
        Ok(())
    }
    pub fn clients(&self) -> Result<Vec<(String, String)>> {
        let mut q = self
            .db
            .prepare("SELECT browser,extension_id FROM paired_client WHERE revoked_at IS NULL ORDER BY approved_at")?;
        Ok(q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
    }

    // Assistant

    pub fn ai_providers(&self) -> Result<Vec<AiProvider>> {
        let mut q = self.db.prepare(
            "SELECT id,kind,name,endpoint,model,secret_ref,
               (SELECT group_concat(data_class) FROM ai_consent c WHERE c.provider_id=p.id) FROM ai_provider p ORDER BY id",
        )?;
        let rows = q.query_map([], |r| {
            Ok(AiProvider {
                id: r.get(0)?,
                kind: r.get(1)?,
                name: r.get(2)?,
                endpoint: r.get(3)?,
                model: r.get(4)?,
                secret_ref: r.get(5)?,
                allowed: r
                    .get::<_, Option<String>>(6)?
                    .map(|a| a.split(',').map(Into::into).collect())
                    .unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn add_ai_provider(
        &self,
        kind: &str,
        name: &str,
        endpoint: Option<&str>,
        model: &str,
        secret_ref: Option<&str>,
    ) -> Result<i64> {
        self.db.execute(
            "INSERT INTO ai_provider(kind,name,endpoint,model,secret_ref) VALUES(?1,?2,?3,?4,?5)",
            params![kind, name, endpoint, model, secret_ref],
        )?;
        Ok(self.db.last_insert_rowid())
    }
    pub fn remove_ai_provider(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM ai_provider WHERE id=?1", [id])?;
        Ok(())
    }
    pub fn set_ai_consent(&self, provider: i64, class: &str, allowed: bool) -> Result<()> {
        if allowed {
            self.db.execute(
                "INSERT INTO ai_consent(provider_id,data_class,granted_at) VALUES(?1,?2,?3) ON CONFLICT DO NOTHING",
                params![provider, class, now_ms()],
            )?;
        } else {
            self.db
                .execute("DELETE FROM ai_consent WHERE provider_id=?1 AND data_class=?2", params![provider, class])?;
        }
        Ok(())
    }
    /// Records that data was sent and its kinds, but never the data itself.
    pub fn log_ai_request(&self, provider: i64, feature: &str, classes: &str, status: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO ai_request_log(provider_id,feature,data_classes,status,at) VALUES(?1,?2,?3,?4,?5)",
            params![provider, feature, classes, status, now_ms()],
        )?;
        Ok(())
    }

    // Site rules

    pub fn save_rules(&mut self, r: &InstalledRules) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO plugin(id,version,publisher_key,package_sha256,enabled,installed_at) VALUES(?1,?2,?3,?4,?5,?6)
             ON CONFLICT(id) DO UPDATE SET version=excluded.version, package_sha256=excluded.package_sha256",
            params![r.id, r.version.to_string(), r.publisher_key, r.sha256.as_slice(), r.enabled, now_ms()],
        )?;
        let json = serde_json::to_string(&r.package).map_err(|e| StoreError::Invalid(e.to_string()))?;
        tx.execute(
            "INSERT INTO setting(key,value_json) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value_json=excluded.value_json",
            params![format!("rules.{}", r.id), json],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn installed_rules(&self) -> Result<Vec<InstalledRules>> {
        let mut q = self.db.prepare(
            "SELECT p.id,p.version,p.publisher_key,p.package_sha256,p.enabled,json_extract(s.value_json,'$')
             FROM plugin p JOIN setting s ON s.key='rules.'||p.id ORDER BY p.installed_at",
        )?;
        let rows = q.query_map([], |r| {
            Ok(InstalledRules {
                id: r.get(0)?,
                version: r.get::<_, String>(1)?.parse().unwrap_or(u32::MAX),
                publisher_key: r.get(2)?,
                sha256: r.get(3)?,
                enabled: r.get(4)?,
                package: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn enable_rules(&self, id: &str, on: bool) -> Result<()> {
        self.db.execute("UPDATE plugin SET enabled=?2 WHERE id=?1", params![id, on])?;
        Ok(())
    }
    pub fn remove_rules(&mut self, id: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM plugin WHERE id=?1", [id])?;
        tx.execute("DELETE FROM setting WHERE key=?1", [format!("rules.{id}")])?;
        tx.commit()?;
        Ok(())
    }
}

fn event(db: &Connection, id: DownloadId, kind: &str, code: Option<&str>) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO download_event(download_id,at,type,code) VALUES(?1,?2,?3,?4)",
        params![id.to_string(), now_ms(), kind, code],
    )?;
    Ok(())
}

fn read(r: &Row) -> rusqlite::Result<Download> {
    fn parse<T: std::str::FromStr>(r: &Row, i: usize) -> rusqlite::Result<T> {
        let s: String = r.get(i)?;
        s.parse().map_err(|_| {
            rusqlite::Error::FromSqlConversionFailure(
                i,
                rusqlite::types::Type::Text,
                format!("unexpected value {s}").into(),
            )
        })
    }
    let validator: Option<String> = r.get(18)?;
    Ok(Download {
        id: parse(r, 0)?,
        kind: if r.get(20)? { DownloadKind::Site } else { parse(r, 1)? },
        state: parse(r, 2)?,
        name: r.get(3)?,
        destination_id: r.get(4)?,
        folder: PathBuf::from(r.get::<_, String>(5)?),
        relative_path: r.get(6)?,
        priority: r.get(7)?,
        total: r.get::<_, Option<i64>>(8)?.map(|v| v as u64),
        error_code: r.get(9)?,
        error_detail: r.get(10)?,
        created_at: r.get(11)?,
        finished_at: r.get(12)?,
        revision: r.get(13)?,
        url: r.get(14)?,
        page_origin: r.get(15)?,
        private_ok: r.get(16)?,
        validator: match r.get::<_, Option<String>>(17)?.as_deref() {
            Some("etag") => validator.map(Validator::Etag),
            Some(_) => validator.map(Validator::LastModified),
            None => None,
        },
        durable: r.get::<_, i64>(19)? as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use DownloadState::*;

    fn new(dest: i64, key: Option<&str>) -> NewDownload {
        NewDownload {
            id: DownloadId::new(),
            request_key: key.map(Into::into),
            kind: DownloadKind::File,
            state: Queued,
            name: "a.zip".into(),
            destination_id: dest,
            url: "https://example.com/a.zip".into(),
            page_origin: None,
            private_ok: false,
        }
    }

    #[test]
    fn survives_reopening_and_recovers_unfinished_work() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.db");
        let d;
        {
            let mut s = Store::open(&path).unwrap();
            let dest = s.add_destination("Downloads", "/tmp", true).unwrap();
            d = new(dest, Some("k"));
            s.add(&d).unwrap();
            assert!(s.add(&new(dest, Some("k"))).is_err(), "one request makes one download");
            assert!(s.transition(d.id, &[Queued], Running, None).unwrap());
            assert!(!s.transition(d.id, &[Queued], Running, None).unwrap(), "started once only");
            let v = Validator::Etag("\"x\"".into());
            let parts = [
                Part { index: 0, start: 0, end: Some(9), durable: 0 },
                Part { index: 1, start: 10, end: Some(19), durable: 0 },
            ];
            s.save_plan(d.id, Some(20), true, Some(&v), &parts).unwrap();
            s.save_durable(d.id, 1, 4).unwrap();
        }
        let mut s = Store::open(&path).unwrap();
        assert_eq!(s.recover().unwrap(), 1);
        let got = s.get(d.id).unwrap().unwrap();
        assert_eq!((got.state, got.total, got.durable), (Queued, Some(20), 4));
        assert_eq!(got.validator, Some(Validator::Etag("\"x\"".into())));
        assert_eq!(s.parts(d.id).unwrap()[1].durable, 4);
        assert_eq!(s.by_request_key("k").unwrap(), Some(d.id));
        s.remove(d.id).unwrap();
        assert!(s.parts(d.id).unwrap().is_empty());
    }

    #[test]
    fn refuses_data_from_a_newer_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.db");
        Store::open(&path).unwrap().db.pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(Store::open(&path), Err(StoreError::TooNew)));
    }

    #[test]
    fn queue_follows_priority_then_age() {
        let mut s = Store::in_memory().unwrap();
        let dest = s.add_destination("d", "/tmp", true).unwrap();
        let ids: Vec<_> = (0..3).map(|_| new(dest, None)).inspect(|d| s.add(d).unwrap()).map(|d| d.id).collect();
        s.set_priority(ids[2], 5).unwrap();
        assert_eq!(s.queued().unwrap(), [ids[2], ids[0], ids[1]]);
    }

    #[test]
    fn library_search_treats_wildcards_as_text() {
        let mut s = Store::in_memory().unwrap();
        let dest = s.add_destination("d", "/tmp", true).unwrap();
        for name in ["/tmp/100%.zip", "/tmp/other.zip"] {
            let d = new(dest, None);
            s.add(&d).unwrap();
            s.add_library_item(d.id, name, 1, "archive", None).unwrap();
        }
        assert_eq!(s.library("100%").unwrap().len(), 1);
        assert_eq!(s.library("").unwrap().len(), 2);
    }

    #[test]
    fn clients_schedules_settings_and_rules() {
        let mut s = Store::in_memory().unwrap();
        s.approve_client("chrome", "x").unwrap();
        assert!(s.client_approved("chrome", "x").unwrap());
        s.revoke_client("chrome", "x").unwrap();
        assert!(!s.client_approved("chrome", "x").unwrap());
        let mut sch = Schedule {
            id: 0,
            name: "Night".into(),
            days_mask: 127,
            start_minute: 60,
            end_minute: 300,
            speed_limit_bps: None,
            enabled: true,
        };
        sch.id = s.save_schedule(&sch).unwrap();
        sch.name = "Late".into();
        assert_eq!(s.save_schedule(&sch).unwrap(), sch.id);
        assert_eq!(s.schedules().unwrap().len(), 1);
        s.set_setting("a", &vec![1, 2]).unwrap();
        assert_eq!(s.setting::<Vec<i32>>("a").unwrap(), Some(vec![1, 2]));
        let rule = CategoryRule {
            category: "Video".into(),
            destination_id: None,
            field: "extension".into(),
            pattern: "mp4".into(),
        };
        s.set_category_rules(&[rule.clone(), CategoryRule { pattern: "mkv".into(), ..rule }]).unwrap();
        assert_eq!(s.category_rules().unwrap().len(), 2);
    }
}
