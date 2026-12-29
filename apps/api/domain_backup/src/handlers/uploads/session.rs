//! Upload sessions: which part may be stored, and which session belongs to whom. No HTTP and no
//! store access. Sessions live in memory only; after a restart an upload starts again.

use std::collections::HashMap;
use std::fs::File;
use std::sync::{Arc, Mutex, PoisonError};

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::complete::CheckResult;
use crate::handlers::packages::finish::ReceivedUpload;
use crate::ports::allocation_store::Allocation;

/// Size of every part except the last. The browser learns it from the server.
pub(crate) const PART_SIZE: u64 = 8 * 1024 * 1024;

pub(crate) type PartDigest = [u8; 32];

/// What to do with a complete part whose digest matches its body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PartAction {
    Store { offset: u64 },
    AlreadyStored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PartRefusal {
    OutOfOrder,
    LengthMismatch,
    /// This part number is stored with other content.
    Conflict,
}

/// The parts received so far, in order from 0.
#[derive(Debug, Clone)]
pub(crate) struct Progress {
    total: u64,
    parts: Vec<PartDigest>,
    whole: Sha256,
}

impl Progress {
    pub(crate) fn new(total: u64) -> Self {
        Self {
            total,
            parts: Vec::new(),
            whole: Sha256::new(),
        }
    }

    /// Length that part `n` must have; `None` past the end of the file.
    pub(crate) fn part_len(total: u64, n: u64) -> Option<u64> {
        let offset = n.checked_mul(PART_SIZE)?;
        let left = total.checked_sub(offset).filter(|left| *left > 0)?;
        Some(left.min(PART_SIZE))
    }

    pub(crate) fn decide(
        &self,
        n: u64,
        len: u64,
        digest: &PartDigest,
    ) -> Result<PartAction, PartRefusal> {
        let next = self.parts.len() as u64;
        let expected = Self::part_len(self.total, n)
            .filter(|_| n <= next)
            .ok_or(PartRefusal::OutOfOrder)?;
        if len != expected {
            return Err(PartRefusal::LengthMismatch);
        }
        match usize::try_from(n).ok().and_then(|n| self.parts.get(n)) {
            None => Ok(PartAction::Store {
                offset: n * PART_SIZE,
            }),
            Some(stored) if stored == digest => Ok(PartAction::AlreadyStored),
            Some(_) => Err(PartRefusal::Conflict),
        }
    }

    /// Count the next part, after it is safely on disk. `whole` is the running digest that
    /// already includes it.
    pub(crate) fn record(&mut self, digest: PartDigest, whole: Sha256) {
        self.parts.push(digest);
        self.whole = whole;
    }

    pub(crate) fn running_digest(&self) -> Sha256 {
        self.whole.clone()
    }

    pub(crate) fn received(&self) -> u64 {
        (self.parts.len() as u64 * PART_SIZE).min(self.total)
    }

    pub(crate) fn is_complete(&self) -> bool {
        self.received() == self.total
    }

    pub(crate) fn sha256(&self) -> String {
        hex::encode(self.whole.clone().finalize())
    }
}

/// Where a session stands. The allocation is `registered` only while `Receiving` or `Checking`.
#[derive(Debug)]
pub(crate) enum Phase {
    Receiving,
    /// One task inspects and stores the package; every caller waits for its result.
    Checking(CheckResult),
    Completed,
    /// The ZIP was refused; the file is already deleted.
    Refused(&'static str),
    /// Cancelled, replaced, expired or released: a caller that still holds it gets a 404.
    Ended,
}

/// The part of a session that changes, behind the session's lock.
#[derive(Debug)]
pub(crate) struct Inner {
    pub phase: Phase,
    /// Open only while parts may still be written.
    pub file: Option<Arc<File>>,
    pub progress: Progress,
}

impl Inner {
    /// End the session and close its file.
    pub(crate) fn end(&mut self) {
        self.phase = Phase::Ended;
        self.file = None;
    }
}

#[derive(Debug)]
pub(crate) struct Session {
    pub id: Uuid,
    pub owner: String,
    pub target: String,
    pub total: u64,
    pub expires_at: DateTime<Utc>,
    pub allocation: Allocation,
    /// Chosen now, so that a repeated complete call can never make a second package.
    pub package_id: Uuid,
    /// Orders parts, complete and cancel. Held while a part is written, never while a body is
    /// read from the network.
    pub inner: tokio::sync::Mutex<Inner>,
}

impl Session {
    pub(crate) fn new(owner: String, target: String, allocation: Allocation, file: File) -> Self {
        let total = allocation.bytes_reserved;
        Self {
            id: Uuid::new_v4(),
            owner,
            target,
            total,
            expires_at: allocation.expires_at,
            allocation,
            package_id: Uuid::new_v4(),
            inner: tokio::sync::Mutex::new(Inner {
                phase: Phase::Receiving,
                file: Some(Arc::new(file)),
                progress: Progress::new(total),
            }),
        }
    }

    pub(crate) fn received_upload(&self, progress: &Progress) -> ReceivedUpload {
        ReceivedUpload {
            package_id: self.package_id,
            target: self.target.clone(),
            allocation: self.allocation.clone(),
            sha256: progress.sha256(),
            bytes: self.total,
        }
    }
}

/// One administrator's place: at most one session, and a gate that orders begin calls.
#[derive(Debug, Default)]
struct Slot {
    current: Option<Arc<Session>>,
    gate: Arc<tokio::sync::Mutex<()>>,
}

/// All sessions of this process. The map lock is short and never held across an await.
#[derive(Debug, Default)]
pub struct UploadSessions {
    slots: Mutex<HashMap<String, Slot>>,
}

impl UploadSessions {
    fn slots(&self) -> std::sync::MutexGuard<'_, HashMap<String, Slot>> {
        self.slots.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Held by a begin call from the end of the old session to the start of the new one.
    pub(crate) fn gate(&self, owner: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut slots = self.slots();
        slots.entry(owner.to_owned()).or_default().gate.clone()
    }

    pub(crate) fn current(&self, owner: &str) -> Option<Arc<Session>> {
        self.slots().get(owner)?.current.clone()
    }

    /// The caller's own session with this id. Another person's session is simply not found.
    pub(crate) fn find(&self, owner: &str, id: Uuid) -> Option<Arc<Session>> {
        self.current(owner).filter(|session| session.id == id)
    }

    pub(crate) fn insert(&self, session: Arc<Session>) {
        let owner = session.owner.clone();
        self.slots().entry(owner).or_default().current = Some(session);
    }

    /// Forget this session, unless a newer one took its place.
    pub(crate) fn remove(&self, session: &Session) {
        if let Some(slot) = self.slots().get_mut(&session.owner) {
            slot.current.take_if(|current| current.id == session.id);
        }
    }

    pub(crate) fn all(&self) -> Vec<Arc<Session>> {
        let slots = self.slots();
        slots.values().filter_map(|s| s.current.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::allocation_store::AllocationState;
    use crate::ports::fixture_storage::StorageKey;

    const A: PartDigest = [1; 32];
    const B: PartDigest = [2; 32];

    fn progress(total: u64, stored: &[PartDigest]) -> Progress {
        let mut progress = Progress::new(total);
        for digest in stored {
            progress.record(*digest, progress.running_digest());
        }
        progress
    }

    fn session(owner: &str) -> Arc<Session> {
        let id = Uuid::new_v4();
        let allocation = Allocation {
            id,
            job_id: None,
            storage_key: StorageKey::from_allocation_id(id),
            state: AllocationState::Registered,
            state_version: 0,
            epoch: 1,
            bytes_reserved: 10,
            expires_at: Utc::now(),
            orphan_grace_until: None,
            cleanup_attempts: 0,
            next_attempt_at: None,
            last_reason_code: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            deleted_at: None,
        };
        let file = tempfile::tempfile().unwrap();
        let session = Session::new(owner.to_owned(), "local-1".to_owned(), allocation, file);
        Arc::new(session)
    }

    #[test]
    fn parts_are_stored_in_order_at_their_offset() {
        let total = 2 * PART_SIZE + 5;
        let store = |offset| Ok(PartAction::Store { offset });
        assert_eq!(progress(total, &[]).decide(0, PART_SIZE, &A), store(0));
        assert_eq!(
            progress(total, &[A]).decide(1, PART_SIZE, &A),
            store(PART_SIZE)
        );
        assert_eq!(
            progress(total, &[A, A]).decide(2, 5, &A),
            store(2 * PART_SIZE),
            "a short last part"
        );
    }

    #[test]
    fn a_gap_and_a_part_past_the_end_are_out_of_order() {
        let total = 2 * PART_SIZE;
        for (stored, n) in [
            (&[][..], 1),
            (&[A][..], 2),
            (&[A, A][..], 2),
            (&[A], u64::MAX),
        ] {
            assert_eq!(
                progress(total, stored).decide(n, PART_SIZE, &A),
                Err(PartRefusal::OutOfOrder),
                "part {n}"
            );
        }
    }

    #[test]
    fn a_wrong_length_is_refused_for_new_and_repeated_parts() {
        let total = PART_SIZE + 5;
        for (stored, n, len) in [
            (&[][..], 0, PART_SIZE - 1),
            (&[][..], 0, PART_SIZE + 1),
            (&[A][..], 1, 4),
            (&[A][..], 1, PART_SIZE),
            (&[A][..], 0, 1),
        ] {
            assert_eq!(
                progress(total, stored).decide(n, len, &A),
                Err(PartRefusal::LengthMismatch),
                "part {n} of {len} bytes"
            );
        }
    }

    #[test]
    fn a_repeated_part_is_accepted_only_with_the_same_content() {
        let progress = progress(3 * PART_SIZE, &[A, B]);
        assert_eq!(
            progress.decide(0, PART_SIZE, &A),
            Ok(PartAction::AlreadyStored)
        );
        assert_eq!(
            progress.decide(0, PART_SIZE, &B),
            Err(PartRefusal::Conflict)
        );
    }

    #[test]
    fn progress_ends_exactly_at_the_total() {
        for (total, parts) in [
            (1, 1),
            (PART_SIZE - 1, 1),
            (PART_SIZE, 1),
            (PART_SIZE + 1, 2),
            (3 * PART_SIZE, 3),
        ] {
            let almost = progress(total, &vec![A; parts - 1]);
            assert!(!almost.is_complete(), "{total}");
            assert_eq!(almost.received(), (parts as u64 - 1) * PART_SIZE);
            let done = progress(total, &vec![A; parts]);
            assert!(done.is_complete(), "{total}");
            assert_eq!(done.received(), total);
            assert_eq!(Progress::part_len(total, parts as u64), None);
        }
    }

    #[test]
    fn the_running_digest_is_the_digest_of_the_whole_file() {
        let mut progress = Progress::new(2 * PART_SIZE);
        let mut whole = Sha256::new();
        for byte in [3_u8, 4] {
            let part = vec![byte; PART_SIZE as usize];
            let mut running = progress.running_digest();
            running.update(&part);
            progress.record(Sha256::digest(&part).into(), running);
            whole.update(&part);
        }
        assert_eq!(progress.sha256(), hex::encode(whole.finalize()));
    }

    #[test]
    fn a_session_is_found_only_by_its_owner() {
        let sessions = UploadSessions::default();
        let mine = session("me");
        sessions.insert(mine.clone());
        sessions.insert(session("other"));
        assert_eq!(sessions.find("me", mine.id).unwrap().id, mine.id);
        assert!(sessions.find("other", mine.id).is_none());
        assert!(sessions.find("nobody", mine.id).is_none());
        assert!(sessions.find("me", Uuid::new_v4()).is_none());
        assert_eq!(sessions.all().len(), 2);
    }

    #[test]
    fn removing_an_old_session_keeps_the_new_one() {
        let sessions = UploadSessions::default();
        let (old, new) = (session("me"), session("me"));
        sessions.insert(old.clone());
        sessions.insert(new.clone());
        sessions.remove(&old);
        assert_eq!(sessions.current("me").unwrap().id, new.id);
        sessions.remove(&new);
        assert!(sessions.current("me").is_none());
    }

    #[test]
    fn ending_a_session_closes_its_file() {
        let session = session("me");
        let mut inner = session.inner.try_lock().unwrap();
        let handle = Arc::downgrade(inner.file.as_ref().unwrap());
        inner.end();
        assert!(handle.upgrade().is_none());
        assert!(matches!(inner.phase, Phase::Ended));
    }
}
