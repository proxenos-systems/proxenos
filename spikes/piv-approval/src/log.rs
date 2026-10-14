// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! JSONL event log: one object per line, `t_us` since the process started and
//! the wall clock in ms. The transcripts are these files.

use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

pub struct Log {
    file: Option<File>,
    t0: Instant,
    /// Echo every event to stderr too (interactive runs).
    echo: bool,
}

impl Log {
    pub fn open(path: Option<&str>, echo: bool) -> Self {
        let file = path.map(|p| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
                .unwrap_or_else(|e| panic!("log {p}: {e}"))
        });
        Self {
            file,
            t0: Instant::now(),
            echo,
        }
    }

    pub fn t_us(&self) -> u128 {
        self.t0.elapsed().as_micros()
    }

    pub fn event(&mut self, kind: &str, mut v: Value) {
        let epoch_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        if let Value::Object(m) = &mut v {
            m.insert("ev".into(), json!(kind));
            m.insert("t_us".into(), json!(self.t_us()));
            m.insert("epoch_ms".into(), json!(epoch_ms));
        }
        let line = v.to_string();
        if let Some(f) = &mut self.file {
            let _ = writeln!(f, "{line}");
        }
        if self.echo {
            eprintln!("{line}");
        }
    }
}
