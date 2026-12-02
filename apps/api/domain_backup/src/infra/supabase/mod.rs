//! Adapters over one Supabase instance (its PostgreSQL and Storage API): shared helpers for the
//! capture and the restore adapter. Connection data reaches child processes only as `PG*`
//! environment variables, never argv (R3).

pub(crate) mod catalog;
pub mod pg_capture;
pub mod pg_restore;

use std::process::Stdio;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use url::Url;

/// Tables of this domain; never captured or truncated by a restore.
pub(crate) const BACKUP_OWN_TABLES: [&str; 7] = [
    "backup_allocations",
    "backup_audit",
    "backup_epoch",
    "backup_idempotency",
    "backup_jobs",
    "backup_packages",
    "seaql_migrations_backup",
];

/// Auth tables a backup captures and a restore replaces (Step 1: FK closure of GoTrue v2.179).
pub(crate) const AUTH_TABLES: [&str; 10] = [
    "auth.users",
    "auth.identities",
    "auth.sessions",
    "auth.refresh_tokens",
    "auth.mfa_factors",
    "auth.mfa_challenges",
    "auth.mfa_amr_claims",
    "auth.one_time_tokens",
    "auth.flow_state",
    "auth.saml_relay_states",
];

/// One entry of the `storage_objects` component. `blob` names the sealed ZIP entry holding the
/// bytes; it is `None` for an object that was flagged during capture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StoredObject {
    pub bucket: String,
    pub name: String,
    pub size: Option<u64>,
    pub mimetype: Option<String>,
    pub etag: Option<String>,
    pub blob: Option<String>,
}

/// Sealed ZIP entry of the object listing: one `StoredObject` per line (JSON Lines).
pub(crate) const OBJECTS_ENTRY: &str = "storage/objects.jsonl.enc";

/// What the manifest says about the backup's consistency (R3): a database and Auth snapshot,
/// Storage listed at that snapshot, but blobs are read later.
pub(crate) const CONSISTENCY: &str =
    "db-auth-snapshot; storage-listed-at-snapshot; not point-in-time";

pub(crate) fn encode_jsonl(objects: &[StoredObject]) -> Result<Vec<u8>, serde_json::Error> {
    let mut out = Vec::new();
    for object in objects {
        serde_json::to_writer(&mut out, object)?;
        out.push(b'\n');
    }
    Ok(out)
}

/// `None` if any line is not a `StoredObject`; blank lines are skipped.
pub(crate) fn parse_jsonl(bytes: &[u8]) -> Option<Vec<StoredObject>> {
    bytes
        .split(|b| *b == b'\n')
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
        .map(|line| serde_json::from_slice(line).ok())
        .collect()
}

/// `PG*` variables for a `postgres://` URL, or `None` if it is not one.
pub(crate) fn pg_env(url: &str) -> Option<Vec<(&'static str, String)>> {
    let url = Url::parse(url).ok()?;
    if !matches!(url.scheme(), "postgres" | "postgresql") {
        return None;
    }
    let decode = |s: &str| {
        percent_encoding::percent_decode_str(s)
            .decode_utf8_lossy()
            .into_owned()
    };
    let mut env = vec![
        (
            "PGHOST",
            url.host_str()?.trim_matches(['[', ']']).to_owned(),
        ),
        ("PGPORT", url.port().unwrap_or(5432).to_string()),
        ("PGUSER", decode(url.username())),
        ("PGDATABASE", decode(url.path().trim_start_matches('/'))),
        ("PGCONNECT_TIMEOUT", "10".to_owned()),
    ];
    if let Some(password) = url.password() {
        env.push(("PGPASSWORD", decode(password)));
    }
    let sslmode = url.query_pairs().find(|(k, _)| k == "sslmode");
    env.push((
        "PGSSLMODE",
        sslmode.map_or_else(|| "prefer".to_owned(), |(_, v)| v.into_owned()),
    ));
    Some(env)
}

/// `<storage_url>/<segments>/<name split on '/'>`, every part percent-encoded.
pub(crate) fn storage_url(base: &str, segments: &[&str], name: Option<&str>) -> Option<Url> {
    let mut url = Url::parse(base).ok()?;
    url.path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(segments)
        .extend(name.into_iter().flat_map(|n| n.split('/')));
    Some(url)
}

/// Run a client tool (`pg_dump`, `pg_restore`, `psql`) with a clean environment plus `env`.
/// Feeds `stdin`, returns stdout capped at `max_out` bytes. stderr is discarded (it can echo
/// connection details). The child is killed if the caller's future is dropped (deadline).
pub(crate) async fn run_tool(
    program: &str,
    args: &[String],
    env: &[(&'static str, String)],
    stdin: &[u8],
    max_out: u64,
) -> Result<Vec<u8>, ()> {
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .stdin(if stdin.is_empty() {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    if let Some(path) = std::env::var_os("PATH") {
        command.env("PATH", path);
    }
    let mut child = command.spawn().map_err(|_| ())?;
    let mut stdout = child.stdout.take().ok_or(())?;
    let mut input = child.stdin.take();
    let feed = async {
        if let Some(input) = input.as_mut() {
            // A tool that exits early closes the pipe; its exit status tells the story.
            let _ = input.write_all(stdin).await;
        }
        drop(input.take());
    };
    let read = async {
        let mut out = Vec::new();
        (&mut stdout)
            .take(max_out + 1)
            .read_to_end(&mut out)
            .await
            .map(|_| out)
    };
    let (_, out) = tokio::join!(feed, read);
    let out = out.map_err(|_| ())?;
    if out.len() as u64 > max_out {
        return Err(());
    }
    match child.wait().await {
        Ok(status) if status.success() => Ok(out),
        _ => Err(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_url_encodes_every_segment() {
        let url = storage_url(
            "http://h:5000/storage/v1/",
            &["object", "b"],
            Some("a b/c?d.txt"),
        )
        .unwrap();
        assert_eq!(
            url.as_str(),
            "http://h:5000/storage/v1/object/b/a%20b/c%3Fd.txt"
        );
        assert!(storage_url("not a url", &[], None).is_none());
    }

    #[test]
    fn pg_env_decodes_parts_and_defaults() {
        let env = pg_env("postgres://us%40er:p%3Aw@db.local:6543/my%20db?sslmode=require").unwrap();
        let get = |k: &str| env.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("PGHOST"), Some("db.local"));
        assert_eq!(get("PGPORT"), Some("6543"));
        assert_eq!(get("PGUSER"), Some("us@er"));
        assert_eq!(get("PGPASSWORD"), Some("p:w"));
        assert_eq!(get("PGDATABASE"), Some("my db"));
        assert_eq!(get("PGSSLMODE"), Some("require"));
        let env = pg_env("postgres://u@h/d").unwrap();
        assert!(env.iter().any(|(k, v)| *k == "PGPORT" && v == "5432"));
        assert!(env.iter().any(|(k, v)| *k == "PGSSLMODE" && v == "prefer"));
        assert!(!env.iter().any(|(k, _)| *k == "PGPASSWORD"));
        assert!(pg_env("http://h/d").is_none());
    }

    #[tokio::test]
    async fn run_tool_pipes_stdin_caps_output_and_checks_status() {
        let sh = |script: &str| vec!["-c".to_owned(), script.to_owned()];
        let out = run_tool("sh", &sh("cat"), &[], b"hello", 16).await.unwrap();
        assert_eq!(out, b"hello");
        assert!(run_tool("sh", &sh("cat"), &[], b"0123456789", 4)
            .await
            .is_err());
        assert!(run_tool("sh", &sh("exit 3"), &[], b"", 4).await.is_err());
        let env = [("PGPASSWORD", "x".to_owned())];
        let out = run_tool("sh", &sh("printf %s \"$PGPASSWORD\""), &env, b"", 8)
            .await
            .unwrap();
        assert_eq!(out, b"x");
        assert!(run_tool("no-such-tool-xyz", &[], &[], b"", 4)
            .await
            .is_err());
    }

    #[test]
    fn consistency_states_the_limit() {
        assert_eq!(
            CONSISTENCY,
            "db-auth-snapshot; storage-listed-at-snapshot; not point-in-time"
        );
        assert!(CONSISTENCY.contains("not point-in-time"));
    }

    #[test]
    fn objects_entry_is_jsonl() {
        assert_eq!(OBJECTS_ENTRY, "storage/objects.jsonl.enc");
    }

    #[test]
    fn jsonl_round_trips_one_object_per_line() {
        let object = |name: &str| StoredObject {
            bucket: "b".into(),
            name: name.into(),
            size: Some(3),
            mimetype: None,
            etag: None,
            blob: Some("storage/blobs/0.enc".into()),
        };
        let objects = vec![object("a"), object("b c")];
        let bytes = encode_jsonl(&objects).unwrap();
        assert_eq!(bytes.iter().filter(|b| **b == b'\n').count(), 2);
        assert!(bytes.ends_with(b"\n"));
        assert_eq!(parse_jsonl(&bytes), Some(objects.clone()));
        assert_eq!(parse_jsonl(b""), Some(vec![]));
        let mut padded = b"\n".to_vec();
        padded.extend_from_slice(&bytes);
        padded.extend_from_slice(b"\n\n");
        assert_eq!(parse_jsonl(&padded), Some(objects));
        assert_eq!(parse_jsonl(b"{\"bucket\":\"b\"}\nnot json\n"), None);
        assert_eq!(parse_jsonl(b"[]"), None, "a JSON array is not JSON Lines");
    }
}
