//! Durable SQLite persistence adapter (E11–E14, R10).
//!
//! Keeps `xingshu-core` zero-dependency and purely deterministic while providing
//! atomic single-transaction commits of world events, idempotency receipts, and
//! outbox records keyed by `(world_id, branch_id)`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use rusqlite::{Connection, TransactionBehavior, params};
use xingshu_core::{
    ActorId, BranchId, BusinessEvent, CoreError, ErrorCode, EventSeq, Receipt, ReceiptStatus,
    RequestId, RevealTick, VisibilityTarget, World, WorldId, WorldTick,
};

pub const STORE_SCHEMA_VERSION: u32 = 2;

fn encode_visibility(v: &VisibilityTarget) -> String {
    match v {
        VisibilityTarget::Actor(a) => format!("actor:{}", a.0),
        VisibilityTarget::Group(ids) => {
            let joined = ids
                .iter()
                .map(|a| a.0.to_string())
                .collect::<Vec<_>>()
                .join(",");
            format!("group:{joined}")
        }
        VisibilityTarget::Public => "public".to_string(),
    }
}

fn decode_visibility(raw: &str, fallback_actor: ActorId) -> VisibilityTarget {
    if raw == "public" {
        return VisibilityTarget::Public;
    }
    if let Some(rest) = raw.strip_prefix("actor:")
        && let Ok(id) = rest.parse::<u64>()
    {
        return VisibilityTarget::Actor(ActorId(id));
    }
    if let Some(rest) = raw.strip_prefix("group:") {
        let mut set = BTreeSet::new();
        for part in rest.split(',').filter(|s| !s.is_empty()) {
            if let Ok(id) = part.parse::<u64>() {
                set.insert(ActorId(id));
            }
        }
        return VisibilityTarget::Group(set);
    }
    VisibilityTarget::Actor(fallback_actor)
}

fn encode_meta(meta: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    for (k, v) in meta {
        out.push_str(&format!("{}:{}{}:{}", k.len(), k, v.len(), v));
    }
    out
}

fn decode_meta(raw: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut rest = raw;
    while !rest.is_empty() {
        let Some((klen_s, after_klen)) = rest.split_once(':') else {
            break;
        };
        let Ok(klen) = klen_s.parse::<usize>() else {
            break;
        };
        if after_klen.len() < klen {
            break;
        }
        let (k, after_k) = after_klen.split_at(klen);
        let Some((vlen_s, after_vlen)) = after_k.split_once(':') else {
            break;
        };
        let Ok(vlen) = vlen_s.parse::<usize>() else {
            break;
        };
        if after_vlen.len() < vlen {
            break;
        }
        let (v, next) = after_vlen.split_at(vlen);
        out.insert(k.to_string(), v.to_string());
        rest = next;
    }
    out
}

fn db_err(ctx: &str, e: impl std::fmt::Display) -> CoreError {
    CoreError::new(ErrorCode::InvalidInput, format!("{ctx}: {e}"))
}

fn status_to_str(status: &ReceiptStatus) -> String {
    match status {
        ReceiptStatus::Applied => "applied".to_string(),
        ReceiptStatus::Conflict => "conflict".to_string(),
        ReceiptStatus::Rejected(code) => format!("rejected:{}", code.as_str()),
        ReceiptStatus::Denied(code) => format!("denied:{}", code.as_str()),
    }
}

/// Durable SQLite world store with atomic event/receipt/outbox commits.
pub struct SqliteWorldStore {
    conn: Connection,
}

impl SqliteWorldStore {
    /// Open or initialize a SQLite store at `path` with WAL mode and strict integrity checks.
    /// Rejects corrupted or incompatible databases without overwriting them (E13).
    pub fn open(path: &Path) -> Result<Self, CoreError> {
        let existed = path.exists();
        let conn = Connection::open(path).map_err(|e| db_err("open sqlite", e))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;",
        )
        .map_err(|e| db_err("configure sqlite", e))?;

        if existed {
            let integrity: String = conn
                .query_row("PRAGMA integrity_check;", [], |r| r.get(0))
                .map_err(|e| db_err("integrity_check", e))?;
            if integrity != "ok" {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    format!("sqlite integrity_check failed: {integrity}"),
                ));
            }
        }

        let store = Self { conn };
        store.ensure_schema()?;
        store.check_schema_version()?;
        Ok(store)
    }

    fn ensure_schema(&self) -> Result<(), CoreError> {
        self.conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS schema_meta (
                    id              INTEGER PRIMARY KEY CHECK (id = 1),
                    schema_version  INTEGER NOT NULL,
                    world_id        TEXT,
                    branch_id       TEXT,
                    world_tick      INTEGER NOT NULL DEFAULT 0,
                    state_digest    TEXT NOT NULL DEFAULT ''
                );
                CREATE TABLE IF NOT EXISTS world_meta (
                    world_id     TEXT NOT NULL,
                    branch_id    TEXT NOT NULL,
                    world_tick   INTEGER NOT NULL DEFAULT 0,
                    state_digest TEXT NOT NULL DEFAULT '',
                    PRIMARY KEY (world_id, branch_id)
                );
                CREATE TABLE IF NOT EXISTS world_events (
                    world_id    TEXT NOT NULL,
                    branch_id   TEXT NOT NULL,
                    event_seq   INTEGER NOT NULL,
                    world_tick  INTEGER NOT NULL,
                    reveal_tick INTEGER NOT NULL,
                    actor_id    INTEGER NOT NULL,
                    visibility  TEXT NOT NULL DEFAULT '',
                    request_id  TEXT NOT NULL,
                    kind        TEXT NOT NULL,
                    detail      TEXT NOT NULL,
                    meta_text   TEXT NOT NULL DEFAULT '',
                    caused_by   INTEGER,
                    PRIMARY KEY (world_id, branch_id, event_seq)
                );
                CREATE TABLE IF NOT EXISTS command_receipts (
                    world_id     TEXT NOT NULL,
                    branch_id    TEXT NOT NULL,
                    actor_id     INTEGER NOT NULL,
                    request_id   TEXT NOT NULL,
                    event_seq    INTEGER NOT NULL,
                    decided_tick INTEGER NOT NULL,
                    payload_hash TEXT NOT NULL,
                    status       TEXT NOT NULL,
                    message      TEXT NOT NULL,
                    PRIMARY KEY (world_id, branch_id, actor_id, request_id)
                );
                CREATE TABLE IF NOT EXISTS outbox (
                    world_id    TEXT NOT NULL,
                    branch_id   TEXT NOT NULL,
                    event_seq   INTEGER NOT NULL,
                    delivered   INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY (world_id, branch_id, event_seq)
                );
                CREATE TABLE IF NOT EXISTS writer_lease (
                    world_id       TEXT PRIMARY KEY,
                    holder_id      TEXT NOT NULL,
                    fencing_token  INTEGER NOT NULL
                );",
            )
            .map_err(|e| db_err("init schema", e))?;
        self.conn
            .execute(
                "INSERT OR IGNORE INTO schema_meta (id, schema_version) VALUES (1, ?1);",
                params![STORE_SCHEMA_VERSION],
            )
            .map_err(|e| db_err("seed schema_meta", e))?;
        Ok(())
    }

    fn check_schema_version(&self) -> Result<(), CoreError> {
        let ver: u32 = self
            .conn
            .query_row(
                "SELECT schema_version FROM schema_meta WHERE id = 1;",
                [],
                |r| r.get(0),
            )
            .map_err(|e| db_err("read schema_version", e))?;
        if ver != STORE_SCHEMA_VERSION {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!("incompatible schema_version {ver} (expected {STORE_SCHEMA_VERSION})"),
            ));
        }
        Ok(())
    }

    /// Atomically commit world events, receipts, outbox records, and digest metadata
    /// inside a single `BEGIN IMMEDIATE` transaction (E11, R10).
    pub fn commit_atomic(&mut self, world: &World, receipts: &[Receipt]) -> Result<(), CoreError> {
        let cfg = world.config();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| db_err("begin tx", e))?;

        let last_seq: u64 = tx
            .query_row(
                "SELECT COALESCE(MAX(event_seq), 0) FROM world_events WHERE world_id = ?1 AND branch_id = ?2;",
                params![cfg.world_id.0, cfg.branch_id.0],
                |r| Ok(r.get::<_, i64>(0)? as u64),
            )
            .map_err(|e| db_err("query max event_seq", e))?;

        for ev in world.events().iter().filter(|e| e.event_seq.0 > last_seq) {
            let vis = encode_visibility(&ev.visibility);
            let meta_s = encode_meta(&ev.meta);
            let caused_by = ev.caused_by.map(|s| s.0 as i64);
            tx.execute(
                "INSERT INTO world_events
                 (world_id, branch_id, event_seq, world_tick, reveal_tick, actor_id, visibility, request_id, kind, detail, meta_text, caused_by)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12);",
                params![
                    cfg.world_id.0,
                    cfg.branch_id.0,
                    ev.event_seq.0 as i64,
                    ev.world_tick.0 as i64,
                    ev.reveal_tick.0 as i64,
                    ev.actor_id.0 as i64,
                    vis,
                    ev.request_id.0,
                    ev.kind,
                    ev.detail,
                    meta_s,
                    caused_by,
                ],
            )
            .map_err(|e| db_err("insert event", e))?;

            tx.execute(
                "INSERT OR IGNORE INTO outbox (world_id, branch_id, event_seq, delivered)
                 VALUES (?1, ?2, ?3, 0);",
                params![cfg.world_id.0, cfg.branch_id.0, ev.event_seq.0 as i64],
            )
            .map_err(|e| db_err("insert outbox", e))?;
        }

        for r in receipts {
            let status_s = status_to_str(&r.status);
            tx.execute(
                "INSERT OR IGNORE INTO command_receipts
                 (world_id, branch_id, actor_id, request_id, event_seq, decided_tick, payload_hash, status, message)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9);",
                params![
                    cfg.world_id.0,
                    cfg.branch_id.0,
                    r.actor_id.0 as i64,
                    r.request_id.0,
                    r.event_seq.0 as i64,
                    r.decided_tick.0 as i64,
                    r.payload_hash,
                    status_s,
                    r.message,
                ],
            )
            .map_err(|e| db_err("insert receipt", e))?;
        }

        let digest = world.state_digest();
        tx.execute(
            "INSERT INTO world_meta (world_id, branch_id, world_tick, state_digest)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(world_id, branch_id) DO UPDATE SET
               world_tick = excluded.world_tick,
               state_digest = excluded.state_digest;",
            params![
                cfg.world_id.0,
                cfg.branch_id.0,
                world.now().0 as i64,
                digest,
            ],
        )
        .map_err(|e| db_err("upsert world_meta", e))?;

        tx.execute(
            "UPDATE schema_meta
             SET world_id = ?1, branch_id = ?2, world_tick = ?3, state_digest = ?4
             WHERE id = 1;",
            params![
                cfg.world_id.0,
                cfg.branch_id.0,
                world.now().0 as i64,
                digest,
            ],
        )
        .map_err(|e| db_err("update meta", e))?;

        tx.commit().map_err(|e| db_err("commit tx", e))?;
        Ok(())
    }

    /// Load committed events scoped to a single `(world_id, branch_id)` (E14).
    pub fn load_events(
        &self,
        world_id: &WorldId,
        branch_id: &BranchId,
    ) -> Result<Vec<BusinessEvent>, CoreError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT event_seq, world_tick, reveal_tick, actor_id, visibility, request_id, kind, detail, meta_text, caused_by
                 FROM world_events
                 WHERE world_id = ?1 AND branch_id = ?2
                 ORDER BY event_seq ASC;",
            )
            .map_err(|e| db_err("prepare load_events", e))?;
        let rows = stmt
            .query_map(params![world_id.0, branch_id.0], |r| {
                let actor_id = ActorId(r.get::<_, i64>(3)? as u64);
                let vis_raw: String = r.get(4)?;
                let meta_raw: String = r.get(8)?;
                let caused_raw: Option<i64> = r.get(9)?;
                Ok(BusinessEvent {
                    event_seq: EventSeq(r.get::<_, i64>(0)? as u64),
                    world_tick: WorldTick(r.get::<_, i64>(1)? as u64),
                    reveal_tick: RevealTick(r.get::<_, i64>(2)? as u64),
                    actor_id,
                    visibility: decode_visibility(&vis_raw, actor_id),
                    request_id: RequestId(r.get(5)?),
                    kind: r.get(6)?,
                    detail: r.get(7)?,
                    meta: decode_meta(&meta_raw),
                    caused_by: caused_raw.map(|v| EventSeq(v as u64)),
                })
            })
            .map_err(|e| db_err("query load_events", e))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| db_err("row load_events", e))?);
        }
        Ok(out)
    }

    /// Count pending (undelivered) outbox entries for `(world_id, branch_id)`.
    pub fn pending_outbox_count(
        &self,
        world_id: &WorldId,
        branch_id: &BranchId,
    ) -> Result<u64, CoreError> {
        let count: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM outbox WHERE world_id = ?1 AND branch_id = ?2 AND delivered = 0;",
                params![world_id.0, branch_id.0],
                |r| r.get(0),
            )
            .map_err(|e| db_err("count outbox", e))?;
        Ok(count as u64)
    }

    /// Mark an outbox entry as delivered after successful dispatch.
    pub fn mark_delivered(
        &self,
        world_id: &WorldId,
        branch_id: &BranchId,
        event_seq: EventSeq,
    ) -> Result<(), CoreError> {
        self.conn
            .execute(
                "UPDATE outbox SET delivered = 1 WHERE world_id = ?1 AND branch_id = ?2 AND event_seq = ?3;",
                params![world_id.0, branch_id.0, event_seq.0 as i64],
            )
            .map_err(|e| db_err("mark delivered", e))?;
        Ok(())
    }

    /// Retrieve persisted receipt status string by idempotency key (E10, E11).
    pub fn lookup_receipt_status(
        &self,
        world_id: &WorldId,
        branch_id: &BranchId,
        actor_id: ActorId,
        request_id: &RequestId,
    ) -> Result<Option<String>, CoreError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT status FROM command_receipts
                 WHERE world_id = ?1 AND branch_id = ?2 AND actor_id = ?3 AND request_id = ?4;",
            )
            .map_err(|e| db_err("prepare receipt lookup", e))?;
        let mut rows = stmt
            .query(params![
                world_id.0,
                branch_id.0,
                actor_id.0 as i64,
                request_id.0
            ])
            .map_err(|e| db_err("query receipt lookup", e))?;
        match rows.next().map_err(|e| db_err("next receipt row", e))? {
            Some(row) => Ok(Some(row.get(0).map_err(|e| db_err("get status", e))?)),
            None => Ok(None),
        }
    }

    /// Verify a backup copy before performing any future schema migration (E12).
    pub fn create_verified_backup(src: &Path, backup: &Path) -> Result<(), CoreError> {
        fs::copy(src, backup).map_err(|e| db_err("copy backup", e))?;
        // Re-open backup and run integrity check to ensure it is recoverable.
        let _verified = Self::open(backup)?;
        Ok(())
    }

    /// Acquire or take over the exclusive writer lease for `world_id`, returning a
    /// strictly increasing fencing token (E30, R27).
    pub fn acquire_writer_lease(
        &mut self,
        world_id: &WorldId,
        holder_id: &str,
    ) -> Result<u64, CoreError> {
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| db_err("begin lease tx", e))?;
        let cur: Option<i64> = tx
            .query_row(
                "SELECT fencing_token FROM writer_lease WHERE world_id = ?1;",
                params![world_id.0],
                |r| r.get(0),
            )
            .ok();
        let next = cur.unwrap_or(0) + 1;
        tx.execute(
            "INSERT INTO writer_lease (world_id, holder_id, fencing_token)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(world_id) DO UPDATE SET holder_id = excluded.holder_id, fencing_token = excluded.fencing_token;",
            params![world_id.0, holder_id, next],
        )
        .map_err(|e| db_err("upsert lease", e))?;
        tx.commit().map_err(|e| db_err("commit lease tx", e))?;
        Ok(next as u64)
    }

    /// Verify that `(holder_id, token)` still holds the active writer lease.
    /// Rejects stale/superseded instances so dual-writing cannot occur (E30, R27).
    pub fn check_writer_lease(
        &self,
        world_id: &WorldId,
        holder_id: &str,
        token: u64,
    ) -> Result<(), CoreError> {
        let row: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT holder_id, fencing_token FROM writer_lease WHERE world_id = ?1;",
                params![world_id.0],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        match row {
            Some((h, t)) if h == holder_id && t as u64 == token => Ok(()),
            _ => Err(CoreError::new(
                ErrorCode::Unauthorized,
                format!("stale or invalid writer lease for world '{}'", world_id.0),
            )),
        }
    }

    /// Read persisted `(world_tick, state_digest)` for a specific `(world_id, branch_id)` (E14).
    pub fn load_meta_digest_for(
        &self,
        world_id: &WorldId,
        branch_id: &BranchId,
    ) -> Result<(u64, String), CoreError> {
        self.conn
            .query_row(
                "SELECT world_tick, state_digest FROM world_meta WHERE world_id = ?1 AND branch_id = ?2;",
                params![world_id.0, branch_id.0],
                |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, String>(1)?)),
            )
            .map_err(|e| db_err("read world_meta digest", e))
    }

    /// Read the most recently committed `(world_tick, state_digest)` from `schema_meta`.
    pub fn load_meta_digest(&self) -> Result<(u64, String), CoreError> {
        self.conn
            .query_row(
                "SELECT world_tick, state_digest FROM schema_meta WHERE id = 1;",
                [],
                |r| Ok((r.get::<_, i64>(0)? as u64, r.get::<_, String>(1)?)),
            )
            .map_err(|e| db_err("read meta digest", e))
    }

    /// Verify that a replayed `World` matches the persisted tick, canonical digest,
    /// and complete event trace stored in SQLite (E11, E14, E20, E22 D2).
    pub fn verify_recovery(&self, replayed: &World) -> Result<(), CoreError> {
        let cfg = replayed.config();
        let (saved_tick, saved_digest) =
            self.load_meta_digest_for(&cfg.world_id, &cfg.branch_id)?;
        if replayed.now().0 != saved_tick {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!(
                    "recovery tick mismatch: persisted={saved_tick} replayed={}",
                    replayed.now().0
                ),
            ));
        }
        let actual_digest = replayed.state_digest();
        if actual_digest != saved_digest {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!(
                    "recovery digest mismatch: persisted={saved_digest} replayed={actual_digest}"
                ),
            ));
        }
        let saved_events = self.load_events(&cfg.world_id, &cfg.branch_id)?;
        let saved_trace: Vec<xingshu_core::TraceStep> = saved_events
            .iter()
            .map(xingshu_core::TraceStep::from)
            .collect();
        let replayed_trace = xingshu_core::extract_trace(replayed);
        if let Some(diff) = xingshu_core::diff_traces(&saved_trace, &replayed_trace) {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!("recovery trace mismatch: {}", diff.reason),
            ));
        }
        Ok(())
    }
}
