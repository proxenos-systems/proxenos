//! Spike harness library: the evidence discipline (results) and the typed
//! JSONL evidence records (evidence) shared by the spike bins.

pub mod evidence;
pub mod results;

/// RFC 3339 `Z`-suffixed timestamp for evidence records (the house format).
pub fn now_rfc3339() -> String {
    time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".into())
}
