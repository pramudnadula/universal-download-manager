-- Downloads
CREATE TABLE download (
  id TEXT PRIMARY KEY,                -- UUIDv7, created by us
  request_key TEXT UNIQUE,            -- browser request, so a repeat never adds a second download
  kind TEXT NOT NULL CHECK (kind IN ('file','hls','dash')),
  state TEXT NOT NULL CHECK (state IN ('checking','queued','running','paused','processing','completed','failed','cancelled')),
  display_name TEXT NOT NULL,
  destination_id INTEGER NOT NULL REFERENCES destination(id),
  relative_path TEXT NOT NULL,        -- resolved and checked before use
  priority INTEGER NOT NULL DEFAULT 0,
  position INTEGER NOT NULL,
  engine TEXT NOT NULL,               -- adapter name, for example 'native-http'
  total_bytes INTEGER CHECK (total_bytes >= 0),
  error_code TEXT, error_detail TEXT,
  created_at INTEGER NOT NULL, started_at INTEGER, finished_at INTEGER,
  revision INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX download_queue ON download(state, priority DESC, position);
CREATE INDEX download_finished ON download(finished_at DESC);

CREATE TABLE destination (
  id INTEGER PRIMARY KEY, label TEXT NOT NULL, root_path TEXT NOT NULL UNIQUE,
  is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0,1))
) STRICT;
CREATE UNIQUE INDEX destination_one_default ON destination(is_default) WHERE is_default = 1;

CREATE TABLE download_source (
  id INTEGER PRIMARY KEY,
  download_id TEXT NOT NULL REFERENCES download(id) ON DELETE CASCADE,
  url TEXT NOT NULL,                  -- without user name or password
  page_origin TEXT,
  validator_kind TEXT CHECK (validator_kind IN ('etag','last_modified')),
  validator TEXT,
  supports_range INTEGER CHECK (supports_range IN (0,1)),
  private_ok INTEGER NOT NULL DEFAULT 0 CHECK (private_ok IN (0,1)), -- user confirmed a local address
  secret_ref TEXT                     -- OS credential store entry holding cookies or headers
) STRICT;
CREATE INDEX source_download ON download_source(download_id);

-- One row per byte range or media segment; written only after the bytes are on disk
CREATE TABLE download_part (
  download_id TEXT NOT NULL REFERENCES download(id) ON DELETE CASCADE,
  track INTEGER NOT NULL DEFAULT 0, part_index INTEGER NOT NULL,
  start_byte INTEGER NOT NULL CHECK (start_byte >= 0),
  end_byte INTEGER CHECK (end_byte >= start_byte),
  durable_bytes INTEGER NOT NULL DEFAULT 0 CHECK (durable_bytes >= 0),
  PRIMARY KEY (download_id, track, part_index)
) STRICT, WITHOUT ROWID;

CREATE TABLE download_event (
  id INTEGER PRIMARY KEY,
  download_id TEXT NOT NULL REFERENCES download(id) ON DELETE CASCADE,
  at INTEGER NOT NULL, type TEXT NOT NULL, code TEXT
) STRICT;
CREATE INDEX event_download ON download_event(download_id, at);

-- Policy: why something was allowed or refused
CREATE TABLE policy_verdict (
  id INTEGER PRIMARY KEY,
  download_id TEXT REFERENCES download(id) ON DELETE SET NULL,
  origin TEXT NOT NULL,               -- scheme and host only
  decision TEXT NOT NULL CHECK (decision IN ('allowed','needs_confirmation','refused')),
  reason TEXT NOT NULL, protection TEXT,
  policy_version INTEGER NOT NULL, at INTEGER NOT NULL
) STRICT;

-- Media library
CREATE TABLE library_item (
  id INTEGER PRIMARY KEY,
  download_id TEXT UNIQUE REFERENCES download(id) ON DELETE SET NULL,
  path TEXT NOT NULL UNIQUE, size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
  media_kind TEXT NOT NULL CHECK (media_kind IN ('video','audio','document','archive','image','other')),
  title TEXT, duration_ms INTEGER, container TEXT, sha256 BLOB CHECK (length(sha256) = 32),
  category_id INTEGER REFERENCES category(id) ON DELETE SET NULL,
  category_source TEXT CHECK (category_source IN ('rule','user','ai')),
  missing_since INTEGER, added_at INTEGER NOT NULL
) STRICT;
CREATE INDEX library_hash ON library_item(sha256) WHERE sha256 IS NOT NULL;
CREATE TABLE media_track (
  item_id INTEGER NOT NULL REFERENCES library_item(id) ON DELETE CASCADE,
  track_index INTEGER NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('video','audio','subtitle')),
  codec TEXT, language TEXT, width INTEGER, height INTEGER, bitrate INTEGER,
  external_path TEXT,                 -- separate subtitle file
  PRIMARY KEY (item_id, track_index)
) STRICT, WITHOUT ROWID;
CREATE TABLE category (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE, destination_id INTEGER REFERENCES destination(id) ON DELETE SET NULL) STRICT;
CREATE TABLE category_rule (
  id INTEGER PRIMARY KEY, category_id INTEGER NOT NULL REFERENCES category(id) ON DELETE CASCADE,
  position INTEGER NOT NULL UNIQUE,
  field TEXT NOT NULL CHECK (field IN ('extension','mime','host','filename')), pattern TEXT NOT NULL
) STRICT;

-- Scheduling
CREATE TABLE schedule (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL,
  days_mask INTEGER NOT NULL CHECK (days_mask BETWEEN 1 AND 127),
  start_minute INTEGER NOT NULL CHECK (start_minute BETWEEN 0 AND 1439),
  end_minute INTEGER NOT NULL CHECK (end_minute BETWEEN 0 AND 1439),
  speed_limit_bps INTEGER CHECK (speed_limit_bps > 0),
  enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1))
) STRICT;
CREATE TABLE schedule_download (
  schedule_id INTEGER NOT NULL REFERENCES schedule(id) ON DELETE CASCADE,
  download_id TEXT NOT NULL REFERENCES download(id) ON DELETE CASCADE,
  PRIMARY KEY (schedule_id, download_id)
) STRICT, WITHOUT ROWID;

-- Browser extensions, plugins and AI
CREATE TABLE paired_client (
  id INTEGER PRIMARY KEY, browser TEXT NOT NULL, extension_id TEXT NOT NULL,
  approved_at INTEGER NOT NULL, last_seen_at INTEGER, revoked_at INTEGER,
  UNIQUE (browser, extension_id)
) STRICT;
CREATE TABLE plugin (
  id TEXT PRIMARY KEY, version TEXT NOT NULL, publisher_key TEXT NOT NULL,
  package_sha256 BLOB NOT NULL CHECK (length(package_sha256) = 32),
  enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0,1)), installed_at INTEGER NOT NULL
) STRICT;
CREATE TABLE plugin_grant (
  plugin_id TEXT NOT NULL REFERENCES plugin(id) ON DELETE CASCADE,
  capability TEXT NOT NULL, scope TEXT NOT NULL, granted_at INTEGER NOT NULL,
  PRIMARY KEY (plugin_id, capability, scope)
) STRICT, WITHOUT ROWID;
CREATE TABLE ai_provider (
  id INTEGER PRIMARY KEY, kind TEXT NOT NULL CHECK (kind IN ('local','remote')),
  name TEXT NOT NULL, endpoint TEXT, model TEXT NOT NULL, secret_ref TEXT
) STRICT;
CREATE TABLE ai_consent (
  provider_id INTEGER NOT NULL REFERENCES ai_provider(id) ON DELETE CASCADE,
  data_class TEXT NOT NULL CHECK (data_class IN ('error_code','filename','media_info','host','full_url')),
  granted_at INTEGER NOT NULL, PRIMARY KEY (provider_id, data_class)
) STRICT, WITHOUT ROWID;
CREATE TABLE ai_request_log (
  id INTEGER PRIMARY KEY, provider_id INTEGER REFERENCES ai_provider(id) ON DELETE SET NULL,
  feature TEXT NOT NULL, data_classes TEXT NOT NULL, status TEXT NOT NULL, at INTEGER NOT NULL
) STRICT;
CREATE TABLE setting (key TEXT PRIMARY KEY, value_json TEXT NOT NULL CHECK (json_valid(value_json))) STRICT, WITHOUT ROWID;
CREATE TABLE site_compatibility (
  origin TEXT PRIMARY KEY,
  status TEXT NOT NULL CHECK (status IN ('supported','partial','refused','unknown')),
  reason TEXT, checked_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
