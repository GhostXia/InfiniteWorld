//! Versioned atomic file persistence with SHA-256 checksum validation (E11–E13).
//!
//! ponytail: Uses a simple single-record versioned text snapshot with temp+sync+rename
//! atomicity for M3 farm verification without pulling a heavy database crate into the
//! farm pack. Upgrade path: migrate multi-table world state/receipt/outbox commits to
//! SQLite (`rusqlite`) once cross-module durable transactions are needed.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use xingshu_core::{CanonicalHasher, CoreError, ErrorCode};

use crate::repair::{FarmField, FixResult};

pub const FARM_SAVE_FORMAT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FarmSnapshot {
    pub format_version: u32,
    pub world_id: String,
    pub rule_version: String,
    pub world_tick: u64,
    pub field: FarmField,
}

impl FarmSnapshot {
    fn encode_payload(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("format_version={}\n", self.format_version));
        out.push_str(&format!("world_id={}\n", self.world_id));
        out.push_str(&format!("rule_version={}\n", self.rule_version));
        out.push_str(&format!("world_tick={}\n", self.world_tick));
        out.push_str(&format!("plot_id={}\n", self.field.plot_id));
        out.push_str(&format!("stock={}\n", self.field.stock));
        out.push_str(&format!("broken={}\n", self.field.broken));
        out.push_str(&format!("generation={}\n", self.field.generation));
        out.push_str(&format!("receipts={}\n", self.field.receipts.len()));
        for (k, (plot, res)) in &self.field.receipts {
            out.push_str(&format!("rcpt={k}:{plot}:{}\n", res.as_str()));
        }
        out
    }

    fn checksum_for(payload: &str) -> String {
        let mut h = CanonicalHasher::new();
        h.update_bytes(payload.as_bytes());
        h.finalize_hex()
    }

    /// Persist atomically via temp file + `sync_all` + rename.
    pub fn save_atomic(&self, path: &Path) -> Result<(), CoreError> {
        let payload = self.encode_payload();
        let checksum = Self::checksum_for(&payload);
        let full = format!("{payload}sha256={checksum}\n");

        let tmp = path.with_extension("tmp");
        {
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .open(&tmp)
                .map_err(|e| CoreError::new(ErrorCode::InvalidInput, format!("open tmp: {e}")))?;
            file.write_all(full.as_bytes())
                .map_err(|e| CoreError::new(ErrorCode::InvalidInput, format!("write tmp: {e}")))?;
            file.sync_all()
                .map_err(|e| CoreError::new(ErrorCode::InvalidInput, format!("sync tmp: {e}")))?;
        }
        // On Windows, rename fails if target exists; remove-then-rename only after tmp is synced.
        if path.exists() {
            fs::remove_file(path).map_err(|e| {
                CoreError::new(ErrorCode::InvalidInput, format!("replace old: {e}"))
            })?;
        }
        fs::rename(&tmp, path)
            .map_err(|e| CoreError::new(ErrorCode::InvalidInput, format!("rename tmp: {e}")))?;
        Ok(())
    }

    /// Load and validate version + checksum.
    /// Rejects corrupted or incompatible files without modifying them (E13).
    pub fn load_checked(path: &Path) -> Result<Self, CoreError> {
        let content = fs::read_to_string(path)
            .map_err(|e| CoreError::new(ErrorCode::InvalidInput, format!("read save: {e}")))?;
        let Some((payload, tail)) = content.rsplit_once("sha256=") else {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "corrupted save: missing sha256 checksum",
            ));
        };
        let expected_hex = tail.trim();
        let actual_hex = Self::checksum_for(payload);
        if expected_hex != actual_hex {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!("corrupted save: checksum mismatch ({expected_hex} != {actual_hex})"),
            ));
        }

        let mut kv: BTreeMap<&str, &str> = BTreeMap::new();
        let mut receipts = BTreeMap::new();
        for line in payload.lines() {
            let Some((k, v)) = line.split_once('=') else {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    format!("malformed line in save: {line}"),
                ));
            };
            if k == "rcpt" {
                let mut parts = v.splitn(3, ':');
                let (Some(rk), Some(plot_s), Some(res_s)) =
                    (parts.next(), parts.next(), parts.next())
                else {
                    return Err(CoreError::new(
                        ErrorCode::InvalidInput,
                        format!("malformed receipt entry: {v}"),
                    ));
                };
                let plot: u64 = plot_s.parse().map_err(|_| {
                    CoreError::new(ErrorCode::InvalidInput, "invalid receipt plot id")
                })?;
                let res = FixResult::from_str_code(res_s).ok_or_else(|| {
                    CoreError::new(ErrorCode::InvalidInput, "invalid receipt result code")
                })?;
                receipts.insert(rk.to_string(), (plot, res));
            } else {
                kv.insert(k, v);
            }
        }

        let parse_u64 = |key: &str| -> Result<u64, CoreError> {
            kv.get(key)
                .ok_or_else(|| CoreError::new(ErrorCode::InvalidInput, format!("missing {key}")))?
                .parse::<u64>()
                .map_err(|_| CoreError::new(ErrorCode::InvalidInput, format!("invalid {key}")))
        };

        let format_version: u32 = parse_u64("format_version")? as u32;
        if format_version != FARM_SAVE_FORMAT_VERSION {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                format!(
                    "incompatible save format_version {format_version} (expected {FARM_SAVE_FORMAT_VERSION})"
                ),
            ));
        }
        let world_id = kv
            .get("world_id")
            .ok_or_else(|| CoreError::new(ErrorCode::InvalidInput, "missing world_id"))?
            .to_string();
        let rule_version = kv
            .get("rule_version")
            .ok_or_else(|| CoreError::new(ErrorCode::InvalidInput, "missing rule_version"))?
            .to_string();
        let world_tick = parse_u64("world_tick")?;
        let plot_id = parse_u64("plot_id")?;
        let stock = parse_u64("stock")?;
        let broken = match kv.get("broken").copied() {
            Some("true") => true,
            Some("false") => false,
            _ => {
                return Err(CoreError::new(
                    ErrorCode::InvalidInput,
                    "missing or invalid broken flag",
                ));
            }
        };
        let generation = parse_u64("generation")?;

        Ok(FarmSnapshot {
            format_version,
            world_id,
            rule_version,
            world_tick,
            field: FarmField {
                plot_id,
                stock,
                broken,
                generation,
                receipts,
            },
        })
    }
}
