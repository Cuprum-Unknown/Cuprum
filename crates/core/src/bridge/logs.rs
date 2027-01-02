//! Structured BepInEx log buffer and untrusted wire parsers for Bridge `logs.v1`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const DEFAULT_CAPACITY: usize = 5000;
pub const MAX_BATCH_ENTRIES: usize = 64;
pub const MAX_TAIL_ENTRIES: usize = 2000;
pub const MAX_SOURCE_CHARS: usize = 128;
pub const MAX_MESSAGE_CHARS: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BridgeLogLevel {
    Fatal,
    Error,
    Warning,
    Message,
    Info,
    Debug,
}

impl BridgeLogLevel {
    pub fn from_wire(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fatal" => Self::Fatal,
            "error" => Self::Error,
            "warning" | "warn" => Self::Warning,
            "message" | "msg" => Self::Message,
            "info" => Self::Info,
            "debug" => Self::Debug,
            _ => Self::Info,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fatal => "fatal",
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Message => "message",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Fatal => "FATAL",
            Self::Error => "ERROR",
            Self::Warning => "WARN",
            Self::Message => "MSG",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeLogEntry {
    pub seq: u64,
    pub ts_ms: u64,
    pub level: BridgeLogLevel,
    pub source: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeLogBatch {
    pub entries: Vec<BridgeLogEntry>,
    pub dropped: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BridgeLogTail {
    pub entries: Vec<BridgeLogEntry>,
    pub dropped: u64,
    pub early_hook: bool,
    pub pre_hook_seeded: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeLogSnapshot {
    pub pid: Option<u32>,
    pub revision: u64,
    pub entries: Vec<BridgeLogEntry>,
    pub dropped: u64,
    pub early_hook: bool,
    pub pre_hook_seeded: bool,
}

#[derive(Debug)]
pub struct BridgeLogBuffer {
    capacity: usize,
    pid: Option<u32>,
    revision: u64,
    entries: BTreeMap<u64, BridgeLogEntry>,
    max_seq: u64,
    remote_dropped: u64,
    local_evicted: u64,
    early_hook: bool,
    pre_hook_seeded: bool,
}

impl Default for BridgeLogBuffer {
    fn default() -> Self {
        Self::new(DEFAULT_CAPACITY)
    }
}

impl BridgeLogBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            pid: None,
            revision: 0,
            entries: BTreeMap::new(),
            max_seq: 0,
            remote_dropped: 0,
            local_evicted: 0,
            early_hook: false,
            pre_hook_seeded: false,
        }
    }

    /// Resets the buffer only when a different game process connects.
    /// Same-PID reconnects preserve prior entries.
    pub fn reset_for_session(&mut self, pid: u32) {
        if self.pid == Some(pid) {
            return;
        }
        self.pid = Some(pid);
        self.entries.clear();
        self.max_seq = 0;
        self.remote_dropped = 0;
        self.local_evicted = 0;
        self.early_hook = false;
        self.pre_hook_seeded = false;
        self.revision = self.revision.saturating_add(1);
    }

    pub fn ingest_batch(&mut self, entries: Vec<BridgeLogEntry>, dropped: u64) {
        let mut changed = false;
        if dropped > self.remote_dropped {
            self.remote_dropped = dropped;
            changed = true;
        }
        for entry in entries {
            if self.entries.len() >= self.capacity
                && self
                    .entries
                    .keys()
                    .next()
                    .is_some_and(|&oldest| entry.seq < oldest)
            {
                continue;
            }
            if !self.entries.contains_key(&entry.seq) {
                self.max_seq = self.max_seq.max(entry.seq);
                self.entries.insert(entry.seq, entry);
                changed = true;
            }
        }
        while self.entries.len() > self.capacity {
            if self.entries.pop_first().is_some() {
                self.local_evicted = self.local_evicted.saturating_add(1);
                changed = true;
            }
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
    }

    pub fn ingest_tail(&mut self, tail: BridgeLogTail) {
        let mut flags_changed = false;
        if tail.early_hook && !self.early_hook {
            self.early_hook = true;
            flags_changed = true;
        }
        if tail.pre_hook_seeded && !self.pre_hook_seeded {
            self.pre_hook_seeded = true;
            flags_changed = true;
        }
        let rev_before = self.revision;
        self.ingest_batch(tail.entries, tail.dropped);
        if flags_changed && self.revision == rev_before {
            self.revision = self.revision.saturating_add(1);
        }
    }

    pub fn last_seq(&self) -> u64 {
        self.max_seq
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn snapshot(&self) -> BridgeLogSnapshot {
        BridgeLogSnapshot {
            pid: self.pid,
            revision: self.revision,
            entries: self.entries.values().cloned().collect(),
            dropped: self.remote_dropped.saturating_add(self.local_evicted),
            early_hook: self.early_hook,
            pre_hook_seeded: self.pre_hook_seeded,
        }
    }

    pub fn clear(&mut self) {
        if self.entries.is_empty() && self.remote_dropped == 0 && self.local_evicted == 0 {
            return;
        }
        self.entries.clear();
        self.remote_dropped = 0;
        self.local_evicted = 0;
        self.revision = self.revision.saturating_add(1);
    }
}

pub fn parse_batch_params(value: &Value) -> Option<BridgeLogBatch> {
    let obj = value.as_object()?;
    let dropped = obj.get("dropped").and_then(Value::as_u64).unwrap_or(0);
    let entries = parse_entries(obj.get("entries"), MAX_BATCH_ENTRIES);
    Some(BridgeLogBatch { entries, dropped })
}

pub fn parse_tail_result(value: &Value) -> Option<BridgeLogTail> {
    let obj = value.as_object()?;
    let dropped = obj.get("dropped").and_then(Value::as_u64).unwrap_or(0);
    let early_hook = obj
        .get("early_hook")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let pre_hook_seeded = obj
        .get("pre_hook_seeded")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let entries = parse_entries(obj.get("entries"), MAX_TAIL_ENTRIES);
    Some(BridgeLogTail {
        entries,
        dropped,
        early_hook,
        pre_hook_seeded,
    })
}

fn parse_entries(value: Option<&Value>, limit: usize) -> Vec<BridgeLogEntry> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(items.len().min(limit));
    for item in items.iter().take(limit) {
        if let Some(entry) = parse_entry(item) {
            out.push(entry);
        }
    }
    out
}

fn parse_entry(value: &Value) -> Option<BridgeLogEntry> {
    let obj = value.as_object()?;
    let seq = obj.get("seq")?.as_u64()?;
    let message = obj.get("message")?.as_str()?;
    let ts_ms = obj.get("ts_ms").and_then(Value::as_u64).unwrap_or(0);
    let level = obj
        .get("level")
        .and_then(Value::as_str)
        .map_or(BridgeLogLevel::Info, BridgeLogLevel::from_wire);
    let source = obj
        .get("source")
        .and_then(Value::as_str)
        .map(|s| truncate_chars(s, MAX_SOURCE_CHARS))
        .unwrap_or_default();
    Some(BridgeLogEntry {
        seq,
        ts_ms,
        level,
        source,
        message: truncate_chars(message, MAX_MESSAGE_CHARS),
    })
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    match input.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => input[..byte_idx].to_owned(),
        None => input.to_owned(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use serde_json::json;

    use super::*;

    fn entry(seq: u64, level: BridgeLogLevel, msg: &str) -> BridgeLogEntry {
        BridgeLogEntry {
            seq,
            ts_ms: seq * 10,
            level,
            source: "BepInEx".to_owned(),
            message: msg.to_owned(),
        }
    }

    #[test]
    fn buffer_deduplicates_orders_and_evicts_at_capacity() {
        let mut buf = BridgeLogBuffer::new(3);
        buf.reset_for_session(100);
        let rev1 = buf.revision();

        // Batch arrives first with seq 3, 4; then tail arrives with seq 1, 2, 3.
        buf.ingest_batch(
            vec![
                entry(4, BridgeLogLevel::Error, "four"),
                entry(3, BridgeLogLevel::Warning, "three"),
            ],
            0,
        );
        buf.ingest_tail(BridgeLogTail {
            entries: vec![
                entry(1, BridgeLogLevel::Info, "one"),
                entry(2, BridgeLogLevel::Info, "two"),
                entry(3, BridgeLogLevel::Warning, "three-dup"),
            ],
            dropped: 5,
            early_hook: true,
            pre_hook_seeded: true,
        });

        let snap = buf.snapshot();
        assert_eq!(snap.pid, Some(100));
        assert!(snap.revision > rev1);
        assert!(snap.early_hook);
        assert!(snap.pre_hook_seeded);
        // Capacity 3 retains seq 2, 3, 4 in ascending order without overwriting seq 3.
        let seqs: Vec<u64> = snap.entries.iter().map(|e| e.seq).collect();
        assert_eq!(seqs, vec![2, 3, 4]);
        assert_eq!(snap.entries[1].message, "three");
        assert_eq!(buf.last_seq(), 4);
        assert_eq!(snap.dropped, 6); // 5 remote + 1 local eviction
    }

    #[test]
    fn same_pid_reconnect_preserves_entries_and_new_pid_resets() {
        let mut buf = BridgeLogBuffer::new(10);
        buf.reset_for_session(42);
        buf.ingest_batch(vec![entry(1, BridgeLogLevel::Info, "hello")], 0);
        let rev = buf.revision();

        buf.reset_for_session(42);
        assert_eq!(buf.revision(), rev);
        assert_eq!(buf.snapshot().entries.len(), 1);

        buf.reset_for_session(43);
        assert!(buf.revision() > rev);
        let snap = buf.snapshot();
        assert_eq!(snap.pid, Some(43));
        assert!(snap.entries.is_empty());
        assert_eq!(buf.last_seq(), 0);
    }

    #[test]
    fn untrusted_parsers_enforce_caps_truncation_and_level_normalization() {
        assert!(parse_batch_params(&json!("not-an-object")).is_none());
        assert!(parse_tail_result(&json!([1, 2, 3])).is_none());

        let long_source = "源".repeat(MAX_SOURCE_CHARS + 20);
        let long_message = "字".repeat(MAX_MESSAGE_CHARS + 50);
        let mut raw_entries = Vec::new();
        for i in 1..=(MAX_BATCH_ENTRIES as u64 + 10) {
            raw_entries.push(json!({
                "seq": i,
                "ts_ms": 123,
                "level": if i == 1 { "weird-level" } else { "ERROR" },
                "source": long_source,
                "message": long_message,
            }));
        }
        let batch = parse_batch_params(&json!({
            "entries": raw_entries,
            "dropped": 7,
        }))
        .unwrap();
        assert_eq!(batch.dropped, 7);
        assert_eq!(batch.entries.len(), MAX_BATCH_ENTRIES);
        assert_eq!(batch.entries[0].level, BridgeLogLevel::Info);
        assert_eq!(batch.entries[1].level, BridgeLogLevel::Error);
        assert_eq!(batch.entries[0].source.chars().count(), MAX_SOURCE_CHARS);
        assert_eq!(batch.entries[0].message.chars().count(), MAX_MESSAGE_CHARS);

        let tail = parse_tail_result(&json!({
            "entries": [
                { "seq": 10, "message": "ok", "level": "fatal" },
                { "missing_seq": true, "message": "skip" },
            ],
            "dropped": 2,
            "early_hook": true,
            "pre_hook_seeded": false,
        }))
        .unwrap();
        assert_eq!(tail.entries.len(), 1);
        assert_eq!(tail.entries[0].level, BridgeLogLevel::Fatal);
        assert!(tail.early_hook);
        assert!(!tail.pre_hook_seeded);
    }
}
