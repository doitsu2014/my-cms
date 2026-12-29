//! The upload routes over the router: every refusal, what ends a session, and what survives a
//! failure. Everything runs on in-memory stores except where a test says it needs PostgreSQL.

use std::cell::RefCell;
use std::io::{Read, Seek, Write};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use domain_interface::AuthenticatedActor;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::close_ended_sessions;
use super::session::PART_SIZE;
use crate::domain::config::BackupConfig;
use crate::domain::instance::test_env;
use crate::handlers::test_support::{
    admin, app_from_state, builder, get, json_of, post_json, send,
};
use crate::handlers::upload_test_support::{stalled_body, whole_upload, Rig, TARGET};
use crate::package::testkit;
use crate::ports::allocation_store::AllocationState;
use crate::ports::audit::AuditEventKind;

type Answer = (StatusCode, Value);

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn begin_request(target: &str, bytes: impl Into<Value>) -> Request<Body> {
    let body = json!({ "target_instance_id": target, "bytes": bytes.into() });
    post_json("/backup/uploads", &body.to_string())
}

fn part_request(id: &str, n: impl ToString, sha256: &str, body: impl Into<Body>) -> Request<Body> {
    let uri = format!(
        "/backup/uploads/{id}/parts/{}?sha256={sha256}",
        n.to_string()
    );
    builder("PUT", &uri)
        .header("content-type", "application/octet-stream")
        .body(body.into())
        .unwrap()
}

fn plain_request(method: Method, uri: &str) -> Request<Body> {
    builder(method.as_str(), uri).body(Body::empty()).unwrap()
}

fn complete_request(id: &str) -> Request<Body> {
    plain_request(Method::POST, &format!("/backup/uploads/{id}/complete"))
}

fn cancel_request(id: &str) -> Request<Body> {
    plain_request(Method::DELETE, &format!("/backup/uploads/{id}"))
}

#[track_caller]
fn assert_refused(answer: &Answer, status: StatusCode, reason: &str) {
    assert_eq!(
        (answer.0, answer.1["reason_code"].as_str()),
        (status, Some(reason)),
        "{}",
        answer.1
    );
}

#[track_caller]
fn assert_not_found(answer: &Answer) {
    assert_refused(answer, StatusCode::NOT_FOUND, "UPLOAD_NOT_FOUND");
}

impl Rig {
    async fn begin(&self, bytes: u64) -> String {
        let (status, body) = self.send(begin_request(TARGET, bytes)).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        body["upload"]["id"].as_str().unwrap().to_owned()
    }

    async fn put(&self, id: &str, n: usize, part: &[u8]) -> Answer {
        self.send(part_request(id, n, &sha(part), part.to_vec()))
            .await
    }

    async fn status(&self, id: &str) -> Answer {
        self.send(get(&format!("/backup/uploads/{id}"))).await
    }

    pub(crate) async fn complete(&self, id: &str) -> Answer {
        self.send(complete_request(id)).await
    }

    async fn cancel(&self, id: &str) -> StatusCode {
        send(&self.app, cancel_request(id)).await.status()
    }

    /// Begin and send every part.
    pub(crate) async fn send_all(&self, file: &[u8]) -> String {
        let id = self.begin(file.len() as u64).await;
        for (n, part) in file.chunks(PART_SIZE as usize).enumerate() {
            let (status, body) = self.put(&id, n, part).await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
        id
    }

    async fn received(&self, id: &str) -> Value {
        let (status, body) = self.status(id).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["upload"]["received_bytes"].clone()
    }

    /// No file, no open handle and no reserved byte is left.
    async fn assert_freed(&self) {
        assert!(self.stored_files().is_empty(), "the file is deleted");
        let states = self.states().await;
        assert!(
            states.iter().all(|s| *s == AllocationState::Deleted),
            "{states:?}"
        );
        assert_eq!(self.open_files().await, 0, "the handle is closed");
    }

    async fn open_files(&self) -> usize {
        let mut open = 0;
        for session in self.files.uploads.all() {
            open += usize::from(session.inner.lock().await.file.is_some());
        }
        open
    }

    /// Let the database say that every reservation expired long ago.
    async fn release_all_reservations(&self) {
        let report = self.reconciler.reconcile(2, Utc::now()).await.unwrap();
        assert!(report.released_allocations > 0);
    }
}

// ------------------------------------------------------------------ begin

#[tokio::test]
async fn begin_reserves_the_exact_size_for_two_hours() {
    let rig = Rig::memory("begin").await;
    let (status, body) = rig.send(begin_request(TARGET, 12_345)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let upload = &body["upload"];
    assert_eq!(upload["target_instance_id"], TARGET);
    assert_eq!(upload["bytes"], 12_345);
    assert_eq!(upload["received_bytes"], 0);
    assert_eq!(upload["part_size"], 8 * 1024 * 1024);
    let row = &rig.allocations().await[0].allocation;
    assert_eq!(row.bytes_reserved, 12_345);
    assert_eq!(upload["expires_at"], json!(row.expires_at));
    let left = row.expires_at - Utc::now();
    assert!(left > chrono::Duration::minutes(119) && left <= chrono::Duration::hours(2));

    let id = upload["id"].as_str().unwrap();
    assert_eq!(rig.status(id).await, (StatusCode::OK, body.clone()));
}

#[tokio::test]
async fn begin_refuses_a_bad_size_or_target_and_reserves_nothing() {
    let rig = Rig::memory("begin-bad").await;
    let limit = 256 * 1024 * 1024_u64;
    let bad = StatusCode::BAD_REQUEST;
    for (request, status, reason) in [
        (
            post_json("/backup/uploads", r#"{"target_instance_id":"local-1"}"#),
            bad,
            "MALFORMED_REQUEST",
        ),
        (begin_request(TARGET, -1), bad, "MALFORMED_REQUEST"),
        (begin_request(TARGET, "10"), bad, "MALFORMED_REQUEST"),
        (begin_request(TARGET, 1.5), bad, "MALFORMED_REQUEST"),
        (begin_request(TARGET, 0), bad, "UPLOAD_EMPTY"),
        (begin_request("other", 10), bad, "INSTANCE_NOT_ALLOWED"),
        (
            begin_request(TARGET, limit + 1),
            StatusCode::PAYLOAD_TOO_LARGE,
            "PAYLOAD_TOO_LARGE",
        ),
    ] {
        assert_refused(&rig.send(request).await, status, reason);
    }
    assert!(rig.allocations().await.is_empty());
    rig.begin(limit).await;
}

#[tokio::test]
async fn begin_without_budget_is_allocation_limit() {
    let rig = Rig::memory_with_budget("begin-budget", 100).await;
    let answer = rig.send(begin_request(TARGET, 101)).await;
    assert_refused(&answer, StatusCode::SERVICE_UNAVAILABLE, "ALLOCATION_LIMIT");
}

#[tokio::test]
async fn new_session_frees_the_old_space_first() {
    let rig = Rig::memory_with_budget("begin-replace", 100).await;
    let old = rig.begin(100).await;
    rig.put(&old, 0, &[7; 100]).await;
    let new = rig.begin(100).await;
    assert_not_found(&rig.status(&old).await);
    assert_not_found(&rig.put(&old, 0, &[7; 100]).await);
    assert_eq!(rig.received(&new).await, 0);
    assert_eq!(rig.stored_files().len(), 1, "only the new file");
    assert_eq!(rig.open_files().await, 1);
}

#[tokio::test]
async fn invalid_begin_keeps_the_running_upload() {
    let rig = Rig::memory("begin-invalid").await;
    let id = rig.begin(3).await;
    for request in [begin_request("other", 3), begin_request(TARGET, 0)] {
        assert_eq!(rig.send(request).await.0, StatusCode::BAD_REQUEST);
    }
    assert_eq!(rig.put(&id, 0, b"abc").await.0, StatusCode::OK);
}

#[tokio::test]
async fn begin_while_checking_changes_nothing() {
    let rig = Rig::memory("begin-busy").await;
    let id = rig.send_all(&testkit::sample_package()).await;
    rig.allocs.hold();
    let checked = async { rig.complete(&id).await };
    let meanwhile = async {
        rig.allocs.wait_held().await;
        let busy = rig.send(begin_request(TARGET, 10)).await;
        assert_refused(&busy, StatusCode::CONFLICT, "UPLOAD_BUSY");
        assert_eq!(rig.allocations().await.len(), 1);
        let size = testkit::sample_package().len();
        assert_eq!(rig.received(&id).await, size, "GET answers while checking");
        rig.allocs.proceed();
    };
    let ((status, body), ()) = tokio::join!(checked, meanwhile);
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

// ------------------------------------------------------------------ parts

/// AC13: each refusal has its code, changes nothing, and the upload can still be finished.
#[tokio::test]
async fn every_bad_part_is_refused_and_the_upload_still_finishes() {
    let rig = Rig::memory("parts").await;
    let mut file = vec![1; PART_SIZE as usize];
    file.extend([2; 10]);
    let (first, last) = file.split_at(PART_SIZE as usize);
    let id = rig.begin(file.len() as u64).await;
    let conflict = StatusCode::CONFLICT;
    let unprocessable = StatusCode::UNPROCESSABLE_ENTITY;

    let gap = rig.put(&id, 1, last).await;
    assert_refused(&gap, conflict, "PART_OUT_OF_ORDER");
    let short = rig.put(&id, 0, &first[1..]).await;
    assert_refused(&short, unprocessable, "PART_LENGTH_MISMATCH");
    let long = rig.put(&id, 0, &[first, &[1]].concat()).await;
    assert_refused(&long, unprocessable, "PART_LENGTH_MISMATCH");
    let request = part_request(&id, 0, &sha(last), first.to_vec());
    let damaged = rig.send(request).await;
    assert_refused(&damaged, unprocessable, "PART_CHECKSUM_MISMATCH");
    for bad in ["", "xyz", &"a".repeat(63), &"g".repeat(64)] {
        let malformed = rig.send(part_request(&id, 0, bad, first.to_vec())).await;
        assert_refused(&malformed, StatusCode::BAD_REQUEST, "MALFORMED_REQUEST");
    }
    let request = part_request(&id, "x", &sha(first), first.to_vec());
    let malformed = rig.send(request).await;
    assert_refused(&malformed, StatusCode::BAD_REQUEST, "MALFORMED_REQUEST");
    assert_eq!(rig.received(&id).await, 0);

    let stored = rig.put(&id, 0, first).await;
    assert_eq!(stored.0, StatusCode::OK);
    assert_eq!(stored.1["upload"]["received_bytes"], PART_SIZE);
    let incomplete = rig.complete(&id).await;
    assert_refused(&incomplete, conflict, "UPLOAD_INCOMPLETE");
    assert_eq!(rig.put(&id, 0, first).await, stored, "a repeat counts once");
    let changed = rig.put(&id, 0, &vec![9; PART_SIZE as usize]).await;
    assert_refused(&changed, conflict, "PART_CONFLICT");
    // A repeat that was damaged on the way is not a different file.
    let request = part_request(&id, 0, &sha(first), vec![9; PART_SIZE as usize]);
    let damaged = rig.send(request).await;
    assert_refused(&damaged, unprocessable, "PART_CHECKSUM_MISMATCH");

    let (status, body) = rig.put(&id, 1, last).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["upload"]["received_bytes"], file.len());
    let past_the_end = rig.put(&id, 2, last).await;
    assert_refused(&past_the_end, conflict, "PART_OUT_OF_ORDER");
    let name = &rig.stored_files()[0];
    let path = rig.root().join("alloc").join(name);
    assert_eq!(sha(&std::fs::read(path).unwrap()), sha(&file));
}

#[tokio::test]
async fn cut_part_changes_nothing() {
    let rig = Rig::memory("cut").await;
    let id = rig.begin(4).await;
    let request = part_request(&id, 0, &sha(b"abcd"), stalled_body(b"ab"));
    let cut = tokio::time::timeout(Duration::from_millis(200), rig.send(request)).await;
    assert!(cut.is_err(), "the body never ends");
    assert_eq!(rig.received(&id).await, 0);
    assert_eq!(rig.put(&id, 0, b"abcd").await.0, StatusCode::OK);
}

#[tokio::test(start_paused = true)]
async fn slow_part_is_a_request_timeout_and_can_be_repeated() {
    let rig = Rig::memory("slow").await;
    let id = rig.begin(4).await;
    let request = part_request(&id, 0, &sha(b"abcd"), stalled_body(b"ab"));
    let slow = rig.send(request).await;
    assert_refused(&slow, StatusCode::REQUEST_TIMEOUT, "REQUEST_TIMEOUT");
    assert_eq!(rig.put(&id, 0, b"abcd").await.0, StatusCode::OK);
}

#[tokio::test]
async fn stalled_part_does_not_block_cancel() {
    let rig = Rig::memory("stalled").await;
    let id = rig.begin(4).await;
    let request = part_request(&id, 0, &sha(b"abcd"), stalled_body(b"ab"));
    let stalled = tokio::spawn(send_owned(rig.app.clone(), request));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let cancel = tokio::time::timeout(Duration::from_secs(5), rig.cancel(&id)).await;
    assert_eq!(cancel, Ok(StatusCode::NO_CONTENT));
    rig.assert_freed().await;
    assert!(!stalled.is_finished());
    stalled.abort();
}

async fn send_owned(app: axum::Router, request: Request<Body>) -> Answer {
    json_of(send(&app, request).await).await
}

// ------------------------------------------------------------------ what ends a session

#[tokio::test]
async fn reservation_released_by_reconcile_ends_the_session() {
    let rig = Rig::memory("reconciled").await;
    for n in 0..3 {
        let id = rig.begin(3).await;
        assert_eq!(rig.put(&id, 0, b"abc").await.0, StatusCode::OK);
        rig.release_all_reservations().await;
        let answer = match n {
            0 => rig.put(&id, 0, b"abc").await,
            1 => rig.status(&id).await,
            _ => rig.complete(&id).await,
        };
        assert_not_found(&answer);
        rig.assert_freed().await;
        assert!(rig.files.uploads.all().is_empty());
    }
}

#[tokio::test]
async fn database_error_keeps_the_session() {
    let rig = Rig::memory("db-down").await;
    let id = rig.begin(3).await;
    rig.allocs.set_down(true);
    let unavailable = StatusCode::SERVICE_UNAVAILABLE;
    assert_refused(
        &rig.put(&id, 0, b"abc").await,
        unavailable,
        "STORE_UNAVAILABLE",
    );
    assert_refused(&rig.status(&id).await, unavailable, "STORE_UNAVAILABLE");
    assert_refused(&rig.complete(&id).await, unavailable, "STORE_UNAVAILABLE");
    assert_eq!(rig.cancel(&id).await, unavailable);
    let replace = rig.send(begin_request(TARGET, 5)).await;
    assert_refused(&replace, unavailable, "STORE_UNAVAILABLE");
    close_ended_sessions(&rig.files).await;
    rig.allocs.set_down(false);
    assert_eq!(rig.put(&id, 0, b"abc").await.0, StatusCode::OK);
}

/// AC15: each way to end an upload frees its file and its space at once.
#[tokio::test]
async fn cancel_refusal_replacement_and_expiry_each_free_file_and_space() {
    let rig = Rig::memory_with_budget("freed", 100).await;
    let id = rig.begin(100).await;
    rig.put(&id, 0, &[1; 100]).await;
    assert_eq!(rig.cancel(&id).await, StatusCode::NO_CONTENT);
    rig.assert_freed().await;
    assert_not_found(&rig.status(&id).await);
    assert_eq!(rig.cancel(&id).await, StatusCode::NOT_FOUND);

    let id = rig.send_all(&[1; 100]).await;
    let refused = rig.complete(&id).await;
    assert_refused(&refused, StatusCode::UNPROCESSABLE_ENTITY, "ZIP_CORRUPT");
    rig.assert_freed().await;
    assert_eq!(rig.audit.count(AuditEventKind::PreflightRejected), 1);
    assert_eq!(rig.complete(&id).await.0, refused.0);
    assert_eq!(
        rig.complete(&id).await.1["reason_code"],
        refused.1["reason_code"]
    );
    assert_eq!(rig.audit.count(AuditEventKind::PreflightRejected), 1);
    assert_not_found(&rig.status(&id).await);
    assert_not_found(&rig.put(&id, 0, &[1; 100]).await);
    assert_eq!(rig.cancel(&id).await, StatusCode::NOT_FOUND);

    rig.begin(100).await;
    let id = rig.begin(100).await;
    assert_eq!(rig.stored_files().len(), 1);

    rig.sweep_and_clean(Utc::now() + chrono::Duration::hours(3))
        .await;
    assert!(rig.stored_files().is_empty());
    assert_not_found(&rig.status(&id).await);
    rig.assert_freed().await;
    rig.begin(100).await;
}

#[tokio::test]
async fn scheduler_closes_ended_sessions() {
    let rig = Rig::memory("scheduler").await;
    rig.begin(3).await;
    close_ended_sessions(&rig.files).await;
    assert_eq!(rig.open_files().await, 1, "a running upload stays");
    rig.release_all_reservations().await;
    close_ended_sessions(&rig.files).await;
    assert!(rig.files.uploads.all().is_empty());
    rig.assert_freed().await;
}

// ------------------------------------------------------------------ complete

#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn repeated_complete_after_audit_failure_never_returns_an_unaudited_package() {
    let rig = Rig::database("audit-twice").await;
    let id = rig.send_all(&testkit::sample_package()).await;
    rig.audit.refuse_uploads(2);
    for _ in 0..2 {
        let refused = rig.complete(&id).await;
        assert_refused(
            &refused,
            StatusCode::SERVICE_UNAVAILABLE,
            "AUDIT_UNAVAILABLE",
        );
        assert_eq!(rig.package_count().await, 0);
    }
    let (status, first) = rig.complete(&id).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let (status, again) = rig.complete(&id).await;
    assert_eq!((status, again), (StatusCode::OK, first));
    assert_eq!(rig.package_count().await, 1);
    assert_eq!(rig.audit.count(AuditEventKind::PackageUploaded), 1);
    assert_eq!(rig.states().await, vec![AllocationState::Written]);
}

/// The package is committed, the answer is lost and every retry fails too. Resume then asks for
/// the state and calls complete again: it gets the package and uploads nothing.
#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn complete_after_lost_commit_answer_returns_one_package() {
    let rig = Rig::database("lost-answer").await;
    let file = testkit::sample_package();
    let id = rig.send_all(&file).await;
    rig.allocs.lose_answers(1);
    rig.allocs.hold();
    let first = async { rig.complete(&id).await };
    let outage = async {
        rig.allocs.wait_held().await;
        rig.allocs.set_down(true);
        rig.allocs.proceed();
    };
    let (lost, ()) = tokio::join!(first, outage);
    let unavailable = StatusCode::SERVICE_UNAVAILABLE;
    assert_refused(&lost, unavailable, "STORE_UNAVAILABLE");
    for _ in 0..3 {
        let retry = rig.complete(&id).await;
        assert_refused(&retry, unavailable, "STORE_UNAVAILABLE");
    }
    rig.allocs.set_down(false);
    close_ended_sessions(&rig.files).await;

    assert_eq!(rig.received(&id).await, file.len(), "resume");
    let (status, body) = rig.complete(&id).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["package"]["sha256"], sha(&file));
    assert_eq!(rig.package_count().await, 1);
    assert_eq!(rig.allocs.marks(), 1);
    assert_eq!(rig.audit.count(AuditEventKind::PackageUploaded), 1);
    assert_eq!(rig.cancel(&id).await, StatusCode::NOT_FOUND);
    assert_eq!(rig.stored_files().len(), 1, "the package stays");
}

/// Only the answer is lost, not the database: the same call already finds the package.
#[tokio::test]
async fn lost_commit_answer_alone_is_healed_by_the_same_call() {
    let rig = Rig::memory("lost-only").await;
    let id = rig.send_all(&testkit::sample_package()).await;
    rig.allocs.lose_answers(1);
    let (status, body) = rig.complete(&id).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(rig.package_count().await, 1);
}

#[tokio::test]
async fn complete_joins_the_running_check() {
    let rig = Rig::memory("join").await;
    let id = rig.send_all(&testkit::sample_package()).await;
    rig.allocs.hold();
    let first = async { rig.complete(&id).await };
    let second = async {
        rig.allocs.wait_held().await;
        let release = async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(rig.cancel(&id).await, StatusCode::CONFLICT);
            rig.allocs.proceed();
        };
        tokio::join!(rig.complete(&id), release).0
    };
    let (first, second) = tokio::join!(first, second);
    assert_eq!(first.0, StatusCode::CREATED, "{}", first.1);
    assert_eq!(second, (StatusCode::OK, first.1));
    assert_eq!(rig.allocs.marks(), 1, "the ZIP is checked once");
}

#[tokio::test]
async fn disconnect_during_complete_still_finishes() {
    let rig = Rig::memory("disconnect").await;
    let id = rig.send_all(&testkit::sample_package()).await;
    rig.allocs.hold();
    let request = tokio::spawn(send_owned(rig.app.clone(), complete_request(&id)));
    rig.allocs.wait_held().await;
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());
    rig.allocs.proceed();
    let (status, body) = rig.complete(&id).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(rig.package_count().await, 1);
    assert_eq!(rig.allocs.marks(), 1);
}

#[tokio::test]
async fn a_panicked_check_returns_the_session_to_receiving() {
    let rig = Rig::memory("panic").await;
    let id = rig.send_all(&testkit::sample_package()).await;
    rig.allocs.panic_next(1);
    let failed = rig.complete(&id).await;
    assert_refused(
        &failed,
        StatusCode::SERVICE_UNAVAILABLE,
        "STORE_UNAVAILABLE",
    );
    let (status, body) = rig.complete(&id).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

#[tokio::test]
async fn reservation_released_during_the_check_is_not_found() {
    let rig = Rig::memory("lost-row").await;
    let id = rig.send_all(&testkit::sample_package()).await;
    rig.allocs.hold();
    let checked = async { rig.complete(&id).await };
    let release = async {
        rig.allocs.wait_held().await;
        rig.release_all_reservations().await;
        rig.allocs.proceed();
    };
    let (answer, ()) = tokio::join!(checked, release);
    assert_not_found(&answer);
    assert_eq!(rig.package_count().await, 0);
    rig.assert_freed().await;
}

// ------------------------------------------------------------------ logs

thread_local! {
    static LOG: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Writes to the log of the current thread, which is one test.
struct ThreadLog;

impl Write for ThreadLog {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        LOG.with_borrow_mut(|log| log.write(bytes))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Capture through a global subscriber: with a scoped one, a parallel test without any
/// subscriber can switch the log statement off for the whole process.
fn capture_log() {
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(|| ThreadLog)
        .finish();
    let _ = tracing::subscriber::set_global_default(subscriber);
    LOG.take();
}

#[tokio::test]
async fn failure_log_has_reason_id_and_bytes_only() {
    const CANARY: &str = "CANARY-token-or-file-name";
    let rig = Rig::memory("log").await;
    capture_log();
    let with_canary = |mut request: Request<Body>| {
        for name in ["authorization", "content-disposition"] {
            request.headers_mut().insert(name, CANARY.parse().unwrap());
        }
        request
    };
    let id = rig.send_all(CANARY.as_bytes()).await;
    let in_parts = rig.send(with_canary(complete_request(&id))).await;
    let whole = whole_upload(CANARY.as_bytes().to_vec());
    let at_once = rig.send(with_canary(whole)).await;

    let log = String::from_utf8(LOG.take()).unwrap();
    let lines: Vec<_> = log
        .lines()
        .filter(|line| line.contains("backup upload failed"))
        .collect();
    assert_eq!(lines.len(), 2, "{log}");
    for (line, answer) in lines.into_iter().zip([in_parts, at_once]) {
        assert_refused(&answer, StatusCode::UNPROCESSABLE_ENTITY, "ZIP_CORRUPT");
        let id = answer.1["correlation_id"].as_str().unwrap();
        let expected = format!(
            "backup upload failed reason=\"ZIP_CORRUPT\" correlation_id=\"{id}\" \
             bytes_received={}",
            CANARY.len()
        );
        assert!(line.ends_with(&expected), "{line}");
    }
    assert!(!log.contains(CANARY), "{log}");
}

// ------------------------------------------------------------------ access (AC16)

/// All five routes, each as a request that would work for its owner.
fn all_routes(id: &str) -> Vec<Request<Body>> {
    vec![
        begin_request(TARGET, 3),
        part_request(id, 0, &sha(b"abc"), b"abc".to_vec()),
        get(&format!("/backup/uploads/{id}")),
        complete_request(id),
        cancel_request(id),
    ]
}

async fn assert_all_forbidden(
    app: &axum::Router,
    id: &str,
    reason: &str,
    change: impl Fn(&mut Request<Body>),
) {
    for mut request in all_routes(id) {
        let name = format!("{} {}", request.method(), request.uri());
        change(&mut request);
        let (status, body) = json_of(send(app, request).await).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{name}: {body}");
        assert_eq!(body["reason_code"], reason, "{name}");
    }
}

fn set(request: &mut Request<Body>, name: &'static str, value: &'static str) {
    let value = axum::http::HeaderValue::from_static(value);
    request.headers_mut().insert(name, value);
}

#[tokio::test]
async fn uploads_access_needs_an_administrator_and_the_right_host() {
    let rig = Rig::memory("access").await;
    let id = rig.begin(3).await;
    let missing_login = |r: &mut Request<Body>| {
        r.extensions_mut().remove::<AuthenticatedActor>();
    };
    assert_all_forbidden(&rig.app, &id, "ROLE_REQUIRED", missing_login).await;
    let writer = |r: &mut Request<Body>| {
        r.extensions_mut().insert(AuthenticatedActor {
            app_roles: vec!["my-headless-cms-writer".to_owned()],
            ..admin()
        });
    };
    assert_all_forbidden(&rig.app, &id, "ROLE_REQUIRED", writer).await;
    let host = |r: &mut Request<Body>| set(r, "host", "evil.example.com");
    assert_all_forbidden(&rig.app, &id, "HOST_NOT_ALLOWED", host).await;
    assert_eq!(rig.received(&id).await, 0, "nothing changed");
}

#[tokio::test]
async fn uploads_access_behind_a_proxy_needs_the_https_marker() {
    let rig = Rig::memory("access-proxy").await;
    let dir = tempfile::tempdir().unwrap();
    let mut env = test_env::env(dir.path(), rig.root(), &[(TARGET, "local")]);
    let host = "cms-api.example.com";
    env.insert("BACKUP_ALLOWED_HOSTS".to_owned(), host.to_owned());
    let mut state = rig.state.clone();
    state.config = BackupConfig::load(|name| env.get(name).cloned(), "0.0.0.0");
    let app = app_from_state(state);

    let plain = |r: &mut Request<Body>| set(r, "host", host);
    assert_all_forbidden(&app, "any", "TLS_REQUIRED", plain).await;
    let http = |r: &mut Request<Body>| {
        set(r, "host", host);
        set(r, "x-forwarded-proto", "http");
    };
    assert_all_forbidden(&app, "any", "TLS_REQUIRED", http).await;
    let mut request = begin_request(TARGET, 3);
    set(&mut request, "host", host);
    set(&mut request, "x-forwarded-proto", "https");
    assert_eq!(send(&app, request).await.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn uploads_access_refuses_a_foreign_origin_on_every_change() {
    let rig = Rig::memory("access-origin").await;
    let id = rig.begin(3).await;
    for mut request in all_routes(&id) {
        let name = format!("{} {}", request.method(), request.uri());
        let changes_state = request.method() != Method::GET;
        set(&mut request, "origin", "https://evil.example.com");
        let (status, body) = rig.send(request).await;
        if changes_state {
            assert_refused(&(status, body), StatusCode::FORBIDDEN, "ORIGIN_NOT_ALLOWED");
        } else {
            assert_eq!(status, StatusCode::OK, "{name}: {body}");
            assert_eq!(body["upload"]["received_bytes"], 0);
        }
    }
    let mut request = part_request(&id, 0, &sha(b"abc"), b"abc".to_vec());
    set(&mut request, "origin", "http://localhost:3002");
    assert_eq!(rig.send(request).await.0, StatusCode::OK);
}

/// The same answer for another administrator's id, an unknown id and a malformed one.
#[tokio::test]
async fn uploads_access_hides_another_administrators_upload() {
    let rig = Rig::memory("access-other").await;
    let id = rig.begin(3).await;
    let other = AuthenticatedActor {
        user_id: "other-admin".to_owned(),
        ..admin()
    };
    for id in [&id, &Uuid::new_v4().to_string(), "not-an-id"] {
        for mut request in all_routes(id).into_iter().skip(1) {
            request.extensions_mut().insert(other.clone());
            assert_not_found(&rig.send(request).await);
        }
    }
    // Two administrators upload side by side.
    let mut request = begin_request(TARGET, 3);
    request.extensions_mut().insert(other);
    assert_eq!(rig.send(request).await.0, StatusCode::CREATED);
    assert_eq!(rig.received(&id).await, 0);
}

// ------------------------------------------------------------------ the whole flow

/// All bytes of a generated package.
fn package_bytes(size: u64) -> Vec<u8> {
    let mut file = testkit::package_of_size(size);
    file.rewind().unwrap();
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).unwrap();
    bytes
}

impl Rig {
    pub(crate) async fn assert_preflight_passes(&self, package: &Value) {
        let request = json!({ "package_id": package["id"], "target_instance_id": TARGET });
        let request = post_json("/backup/preflight", &request.to_string());
        let (status, body) = self.send(request).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["verdict"], "passed", "{body}");
    }
}

/// AC14: cut in the middle of a part, resumed from the last whole part.
#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn resumed_upload_has_the_right_sha256_and_passes_preflight() {
    let rig = Rig::database("resume").await;
    let file = package_bytes(2 * PART_SIZE + 4321);
    let parts: Vec<_> = file.chunks(PART_SIZE as usize).collect();
    let id = rig.begin(file.len() as u64).await;
    assert_eq!(rig.put(&id, 0, parts[0]).await.0, StatusCode::OK);
    let cut = part_request(&id, 1, &sha(parts[1]), stalled_body(b"PK"));
    let cut = tokio::time::timeout(Duration::from_millis(200), rig.send(cut)).await;
    assert!(cut.is_err());

    let received = rig.received(&id).await.as_u64().unwrap();
    assert_eq!(received, PART_SIZE, "the last whole part");
    for (n, part) in parts
        .iter()
        .enumerate()
        .skip((received / PART_SIZE) as usize)
    {
        assert_eq!(rig.put(&id, n, part).await.0, StatusCode::OK);
    }
    let (status, body) = rig.complete(&id).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["package"]["sha256"], sha(&file));
    assert_eq!(body["package"]["bytes"], file.len());
    assert_eq!(rig.audit.count(AuditEventKind::PackageUploaded), 1);
    rig.assert_preflight_passes(&body["package"]).await;
}

/// A restart loses the sessions, and its reconcile frees their space.
#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer"]
async fn after_restart_upload_starts_again() {
    let mut rig = Rig::database("restart").await;
    let file = testkit::sample_package();
    let old = rig.send_all(&file).await;

    rig.restart().await;
    assert_not_found(&rig.status(&old).await);
    assert_not_found(&rig.complete(&old).await);
    assert!(rig.stored_files().is_empty(), "the old file is gone");

    let new = rig.send_all(&file).await;
    let (status, body) = rig.complete(&new).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["package"]["sha256"], sha(&file));
    rig.assert_preflight_passes(&body["package"]).await;
}

/// AC12: a package of exactly 256 MiB, in 32 parts, then preflight inside the request limit.
/// The time counts only in a release build, because hashing is slow without optimisation.
#[tokio::test]
#[ignore = "requires Docker for PostgreSQL testcontainer; writes about 512 MiB of temporary files"]
async fn package_at_the_limit_uploads_and_preflights_in_time() {
    const LIMIT: u64 = 268_435_456;
    let rig = Rig::database("limit").await;
    let too_large = rig.send(begin_request(TARGET, LIMIT + 1)).await;
    assert_refused(
        &too_large,
        StatusCode::PAYLOAD_TOO_LARGE,
        "PAYLOAD_TOO_LARGE",
    );

    let mut file = testkit::package_of_size(LIMIT);
    file.rewind().unwrap();
    let started = Instant::now();
    let id = rig.begin(LIMIT).await;
    let mut whole = Sha256::new();
    let mut part = vec![0; PART_SIZE as usize];
    for n in 0..32 {
        file.read_exact(&mut part).unwrap();
        whole.update(&part);
        let (status, body) = rig.put(&id, n, &part).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let uploaded = started.elapsed();
    let started = Instant::now();
    let (status, body) = rig.complete(&id).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let completed = started.elapsed();
    assert_eq!(body["package"]["bytes"], LIMIT);
    assert_eq!(body["package"]["sha256"], hex::encode(whole.finalize()));

    let started = Instant::now();
    rig.assert_preflight_passes(&body["package"]).await;
    let preflight = started.elapsed();
    println!(
        "{LIMIT} bytes in 32 parts: upload {uploaded:?}, complete {completed:?}, \
         preflight {preflight:?}, optimised build: {}",
        !cfg!(debug_assertions)
    );
    if !cfg!(debug_assertions) {
        assert!(preflight < Duration::from_secs(30), "{preflight:?}");
        assert!(completed < Duration::from_secs(30), "{completed:?}");
    }
}
