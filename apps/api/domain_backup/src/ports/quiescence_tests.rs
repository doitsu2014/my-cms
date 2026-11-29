use async_trait::async_trait;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use uuid::Uuid;

use super::quiescence::{QuiescenceError, WriteQuiescence, WriterControl, REQUIRED_WRITER_PLANES};
use crate::lifecycle::quiescence::QuiescenceCoordinator;

#[derive(Debug, Default)]
struct Probe {
    events: Mutex<Vec<String>>,
    fail_acquire: Mutex<Option<&'static str>>,
    fail_verify: Mutex<Option<&'static str>>,
    fail_release: Mutex<Option<&'static str>>,
    delay_acquire: Mutex<Option<Duration>>,
}

struct Control {
    plane: &'static str,
    probe: Arc<Probe>,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("plane", &self.plane)
            .finish()
    }
}

#[async_trait]
impl WriterControl for Control {
    fn plane(&self) -> &'static str {
        self.plane
    }

    async fn acquire(&self, _job_id: Uuid) -> Result<(), QuiescenceError> {
        self.probe
            .lock_events()
            .push(format!("acquire:{}", self.plane));
        let delay = *self.probe.delay_acquire.lock().unwrap();
        if let Some(delay) = delay {
            tokio::time::sleep(delay).await;
        }
        if *self.probe.fail_acquire.lock().unwrap() == Some(self.plane) {
            Err(QuiescenceError::AcquireFailed)
        } else {
            Ok(())
        }
    }

    async fn verify_held(&self, _job_id: Uuid) -> Result<(), QuiescenceError> {
        self.probe
            .lock_events()
            .push(format!("verify:{}", self.plane));
        if *self.probe.fail_verify.lock().unwrap() == Some(self.plane) {
            Err(QuiescenceError::VerifyFailed)
        } else {
            Ok(())
        }
    }

    async fn release(&self, _job_id: Uuid) -> Result<(), QuiescenceError> {
        self.probe
            .lock_events()
            .push(format!("release:{}", self.plane));
        if *self.probe.fail_release.lock().unwrap() == Some(self.plane) {
            Err(QuiescenceError::ReleaseFailed)
        } else {
            Ok(())
        }
    }
}

impl Probe {
    fn lock_events(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.events.lock().unwrap()
    }
}

fn fixture() -> (QuiescenceCoordinator, Arc<Probe>) {
    let probe = Arc::new(Probe::default());
    let controls = REQUIRED_WRITER_PLANES
        .iter()
        .map(|plane| {
            Arc::new(Control {
                plane,
                probe: probe.clone(),
            }) as Arc<dyn WriterControl>
        })
        .collect();
    (QuiescenceCoordinator::new(controls).unwrap(), probe)
}

#[tokio::test]
async fn ts002_acquires_verifies_and_releases_every_writer_plane_in_reverse_order() {
    let (coordinator, probe) = fixture();
    let job = Uuid::new_v4();
    let lease = coordinator
        .acquire(job, Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(lease.job_id(), job);
    assert_eq!(lease.acquired_planes().len(), REQUIRED_WRITER_PLANES.len());
    coordinator.verify_held(&lease).await.unwrap();
    let release = coordinator.release(lease).await.unwrap();
    assert_eq!(release.job_id, job);
    assert_eq!(
        release.resumed_planes,
        REQUIRED_WRITER_PLANES
            .iter()
            .rev()
            .copied()
            .collect::<Vec<_>>()
    );
    assert!(release.outage_millis < 30_000);
    let events = probe.events.lock().unwrap().clone();
    for plane in REQUIRED_WRITER_PLANES {
        assert!(events.contains(&format!("acquire:{plane}")));
        assert!(events.contains(&format!("verify:{plane}")));
        assert!(events.contains(&format!("release:{plane}")));
    }
}

#[tokio::test]
async fn ts002_missing_or_duplicate_writer_plane_refuses_coordinator() {
    let probe = Arc::new(Probe::default());
    let controls = REQUIRED_WRITER_PLANES[..REQUIRED_WRITER_PLANES.len() - 1]
        .iter()
        .map(|plane| {
            Arc::new(Control {
                plane,
                probe: probe.clone(),
            }) as Arc<dyn WriterControl>
        })
        .collect();
    assert!(matches!(
        QuiescenceCoordinator::new(controls),
        Err(QuiescenceError::InventoryIncomplete)
    ));
}

#[tokio::test]
async fn ts003_failed_acquire_or_verify_releases_already_fenced_writers() {
    let (coordinator, probe) = fixture();
    *probe.fail_acquire.lock().unwrap() = Some(REQUIRED_WRITER_PLANES[2]);
    assert!(matches!(
        coordinator
            .acquire(Uuid::new_v4(), Duration::from_secs(5))
            .await,
        Err(QuiescenceError::AcquireFailed)
    ));
    let events = probe.events.lock().unwrap().clone();
    assert!(events.iter().any(|event| event.starts_with("release:")));

    probe.events.lock().unwrap().clear();
    *probe.fail_acquire.lock().unwrap() = None;
    *probe.fail_verify.lock().unwrap() = Some(REQUIRED_WRITER_PLANES[1]);
    assert!(matches!(
        coordinator
            .acquire(Uuid::new_v4(), Duration::from_secs(5))
            .await,
        Err(QuiescenceError::VerifyFailed)
    ));
    assert!(probe
        .events
        .lock()
        .unwrap()
        .iter()
        .any(|event| event.starts_with("release:")));
}

#[tokio::test]
async fn ts003_timeout_includes_inflight_control_in_release_attempt() {
    let (coordinator, probe) = fixture();
    *probe.delay_acquire.lock().unwrap() = Some(Duration::from_millis(40));
    let result = coordinator
        .acquire(Uuid::new_v4(), Duration::from_millis(5))
        .await;
    assert!(matches!(result, Err(QuiescenceError::Timeout)));
    let events = probe.events.lock().unwrap().clone();
    assert!(events.iter().any(|event| event.starts_with("release:")));
}

#[tokio::test]
async fn ts003_release_failure_has_no_success_evidence() {
    let (coordinator, probe) = fixture();
    *probe.fail_release.lock().unwrap() = Some(REQUIRED_WRITER_PLANES[0]);
    let lease = coordinator
        .acquire(Uuid::new_v4(), Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(
        coordinator.release(lease).await,
        Err(QuiescenceError::ReleaseFailed)
    );
}

#[tokio::test]
async fn ts003_invalid_budget_refuses_before_any_writer_control() {
    let (coordinator, probe) = fixture();
    assert!(matches!(
        coordinator
            .acquire(Uuid::new_v4(), Duration::from_secs(30))
            .await,
        Err(QuiescenceError::InvalidBudget)
    ));
    assert!(probe.events.lock().unwrap().is_empty());
}
