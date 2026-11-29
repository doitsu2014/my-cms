//! TS-002/TS-003 synthetic integration harness for all-writer quiescence.
//!
//! This fixture has one real write probe per required writer plane. The probes inspect
//! shared control state; they are not event-log assertions. The watchdog is an
//! independent in-process test task over shared state and models an owner/process
//! disappearing by marking the lease dead. This is synthetic evidence only: it does
//! not prove GoTrue, Storage, PostgreSQL, or Compose adapters.

use async_trait::async_trait;
use domain_backup::lifecycle::quiescence::QuiescenceCoordinator;
use domain_backup::ports::quiescence::{
    QuiescenceError, WriteQuiescence, WriterControl, REQUIRED_WRITER_PLANES,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProbeResult {
    Allowed,
    DeniedWhileQuiesced,
}

#[derive(Debug, Default)]
struct Registry {
    leases: Mutex<HashMap<Uuid, LeaseState>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LeaseState {
    dead: bool,
}

impl Registry {
    fn register(&self, job_id: Uuid) {
        self.leases
            .lock()
            .expect("registry lock")
            .entry(job_id)
            .or_insert(LeaseState { dead: false });
    }

    fn mark_dead(&self, job_id: Uuid) {
        if let Some(lease) = self.leases.lock().expect("registry lock").get_mut(&job_id) {
            lease.dead = true;
        }
    }

    fn is_dead(&self, job_id: Uuid) -> bool {
        self.leases
            .lock()
            .expect("registry lock")
            .get(&job_id)
            .is_some_and(|lease| lease.dead)
    }

    fn remove(&self, job_id: Uuid) {
        self.leases.lock().expect("registry lock").remove(&job_id);
    }
}

#[derive(Debug, Default)]
struct PlaneState {
    held_by: Option<Uuid>,
    writes_allowed: u64,
    reads_allowed: u64,
    release_order: Vec<&'static str>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Behavior {
    fail_acquire: bool,
    fail_verify: bool,
    fail_release: bool,
    delay_before_fence: Option<Duration>,
    delay_after_fence: Option<Duration>,
}

#[derive(Debug)]
struct SyntheticPlane {
    name: &'static str,
    state: Arc<Mutex<PlaneState>>,
    registry: Arc<Registry>,
    behavior: Mutex<Behavior>,
}

impl SyntheticPlane {
    fn new(name: &'static str, registry: Arc<Registry>) -> Arc<Self> {
        Arc::new(Self {
            name,
            state: Arc::new(Mutex::new(PlaneState::default())),
            registry,
            behavior: Mutex::new(Behavior::default()),
        })
    }

    fn set_behavior(&self, behavior: Behavior) {
        *self.behavior.lock().expect("behavior lock") = behavior;
    }

    fn write_probe(&self, _payload: &[u8]) -> ProbeResult {
        let mut state = self.state.lock().expect("plane lock");
        if state.held_by.is_some() {
            ProbeResult::DeniedWhileQuiesced
        } else {
            state.writes_allowed += 1;
            ProbeResult::Allowed
        }
    }

    fn read_probe(&self) -> Result<(), QuiescenceError> {
        self.state.lock().expect("plane lock").reads_allowed += 1;
        Ok(())
    }

    fn was_released(&self) -> bool {
        self.state.lock().expect("plane lock").held_by.is_none()
    }

    fn force_release_from_watchdog(&self, job_id: Uuid) {
        let mut state = self.state.lock().expect("plane lock");
        if state.held_by == Some(job_id) {
            state.held_by = None;
            state.release_order.push(self.name);
        }
    }
}

struct FenceGuard {
    plane: Arc<SyntheticPlane>,
    job_id: Uuid,
    committed: bool,
}

impl FenceGuard {
    fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for FenceGuard {
    fn drop(&mut self) {
        if !self.committed {
            self.plane.force_release_from_watchdog(self.job_id);
        }
    }
}

#[async_trait]
impl WriterControl for SyntheticPlane {
    fn plane(&self) -> &'static str {
        self.name
    }

    async fn acquire(&self, job_id: Uuid) -> Result<(), QuiescenceError> {
        let behavior = *self.behavior.lock().expect("behavior lock");
        if let Some(delay) = behavior.delay_before_fence {
            tokio::time::sleep(delay).await;
        }
        if behavior.fail_acquire {
            return Err(QuiescenceError::AcquireFailed);
        }

        {
            let mut state = self.state.lock().expect("plane lock");
            state.held_by = Some(job_id);
        }
        self.registry.register(job_id);
        let guard = FenceGuard {
            plane: Arc::new(Self {
                name: self.name,
                state: Arc::clone(&self.state),
                registry: Arc::clone(&self.registry),
                behavior: Mutex::new(behavior),
            }),
            job_id,
            committed: false,
        };
        if let Some(delay) = behavior.delay_after_fence {
            tokio::time::sleep(delay).await;
        }
        if behavior.fail_acquire {
            return Err(QuiescenceError::AcquireFailed);
        }
        guard.commit();
        Ok(())
    }

    async fn verify_held(&self, job_id: Uuid) -> Result<(), QuiescenceError> {
        if self.behavior.lock().expect("behavior lock").fail_verify {
            return Err(QuiescenceError::VerifyFailed);
        }
        (self.state.lock().expect("plane lock").held_by == Some(job_id))
            .then_some(())
            .ok_or(QuiescenceError::VerifyFailed)
    }

    async fn release(&self, job_id: Uuid) -> Result<(), QuiescenceError> {
        let behavior = *self.behavior.lock().expect("behavior lock");
        if behavior.fail_release {
            return Err(QuiescenceError::ReleaseFailed);
        }
        let mut state = self.state.lock().expect("plane lock");
        if state.held_by == Some(job_id) {
            state.held_by = None;
            state.release_order.push(self.name);
        }
        Ok(())
    }
}

#[derive(Debug)]
struct SyntheticHarness {
    registry: Arc<Registry>,
    planes: Vec<Arc<SyntheticPlane>>,
    coordinator: Arc<QuiescenceCoordinator>,
}

impl SyntheticHarness {
    fn new() -> Self {
        let registry = Arc::new(Registry::default());
        let planes: Vec<_> = REQUIRED_WRITER_PLANES
            .iter()
            .map(|name| SyntheticPlane::new(name, Arc::clone(&registry)))
            .collect();
        let controls = planes
            .iter()
            .cloned()
            .map(|plane| plane as Arc<dyn WriterControl>)
            .collect();
        let coordinator = Arc::new(
            QuiescenceCoordinator::new(controls).expect("complete synthetic writer inventory"),
        );
        Self {
            registry,
            planes,
            coordinator,
        }
    }

    fn plane(&self, name: &'static str) -> &Arc<SyntheticPlane> {
        self.planes
            .iter()
            .find(|plane| plane.name == name)
            .expect("required plane exists")
    }

    fn assert_write_denied(&self) {
        for plane in &self.planes {
            assert_eq!(
                plane.write_probe(b"synthetic-write"),
                ProbeResult::DeniedWhileQuiesced,
                "writer probe for {} must be denied while lease is held",
                plane.name
            );
        }
    }

    fn assert_write_allowed(&self) {
        for plane in &self.planes {
            assert_eq!(
                plane.write_probe(b"synthetic-write"),
                ProbeResult::Allowed,
                "writer probe for {} must succeed after release",
                plane.name
            );
        }
    }
}

#[derive(Debug, Clone)]
struct SyntheticWatchdog {
    registry: Arc<Registry>,
    planes: Vec<Arc<SyntheticPlane>>,
}

impl SyntheticWatchdog {
    fn from_harness(harness: &SyntheticHarness) -> Self {
        Self {
            registry: Arc::clone(&harness.registry),
            planes: harness.planes.clone(),
        }
    }

    fn spawn_recovery(&self, job_id: Uuid, grace: Duration) -> JoinHandle<bool> {
        let watchdog = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(grace).await;
            if !watchdog.registry.is_dead(job_id) {
                return false;
            }
            for plane in &watchdog.planes {
                plane.force_release_from_watchdog(job_id);
            }
            watchdog.registry.remove(job_id);
            true
        })
    }
}

#[tokio::test]
async fn ts002_synthetic_writer_probes_are_denied_then_allowed() {
    let harness = SyntheticHarness::new();
    let job_id = Uuid::new_v4();
    let outage_started = Instant::now();
    let lease = harness
        .coordinator
        .acquire(job_id, Duration::from_secs(5))
        .await
        .expect("synthetic all-writer acquisition");
    harness.coordinator.verify_held(&lease).await.unwrap();

    // Reads remain available while every concrete synthetic write probe is denied.
    for plane in &harness.planes {
        plane.read_probe().unwrap();
    }
    harness.assert_write_denied();

    let release = harness
        .coordinator
        .release(lease)
        .await
        .expect("synthetic all-writer release");
    assert_eq!(
        release.resumed_planes,
        REQUIRED_WRITER_PLANES
            .iter()
            .rev()
            .copied()
            .collect::<Vec<_>>()
    );
    harness.assert_write_allowed();
    let elapsed = outage_started.elapsed();
    println!(
        "synthetic_normal_release_elapsed_ms={}",
        elapsed.as_millis()
    );
    assert!(
        elapsed < Duration::from_secs(30),
        "observed synthetic outage exceeded the strict bound: {elapsed:?}"
    );
}

#[tokio::test]
async fn ts003_synthetic_partial_timeout_and_verification_failures_clean_up() {
    let harness = SyntheticHarness::new();
    harness
        .plane(REQUIRED_WRITER_PLANES[2])
        .set_behavior(Behavior {
            fail_acquire: true,
            ..Behavior::default()
        });
    assert!(matches!(
        harness
            .coordinator
            .acquire(Uuid::new_v4(), Duration::from_secs(5))
            .await,
        Err(QuiescenceError::AcquireFailed)
    ));
    harness.assert_write_allowed();
    assert!(harness.planes.iter().all(|plane| plane.was_released()));

    let harness = SyntheticHarness::new();
    harness
        .plane(REQUIRED_WRITER_PLANES[1])
        .set_behavior(Behavior {
            fail_verify: true,
            ..Behavior::default()
        });
    assert!(matches!(
        harness
            .coordinator
            .acquire(Uuid::new_v4(), Duration::from_secs(5))
            .await,
        Err(QuiescenceError::VerifyFailed)
    ));
    harness.assert_write_allowed();
    assert!(harness.planes.iter().all(|plane| plane.was_released()));

    let harness = SyntheticHarness::new();
    harness
        .plane(REQUIRED_WRITER_PLANES[1])
        .set_behavior(Behavior {
            delay_after_fence: Some(Duration::from_millis(100)),
            ..Behavior::default()
        });
    assert!(matches!(
        harness
            .coordinator
            .acquire(Uuid::new_v4(), Duration::from_millis(10))
            .await,
        Err(QuiescenceError::Timeout)
    ));
    harness.assert_write_allowed();
    assert!(harness.planes.iter().all(|plane| plane.was_released()));
}

#[tokio::test]
async fn ts003_cancellation_is_recovered_by_an_independent_watchdog() {
    let harness = SyntheticHarness::new();
    harness
        .plane(REQUIRED_WRITER_PLANES[1])
        .set_behavior(Behavior {
            delay_before_fence: Some(Duration::from_millis(100)),
            ..Behavior::default()
        });
    let job_id = Uuid::new_v4();
    let coordinator = Arc::clone(&harness.coordinator);
    let acquire =
        tokio::spawn(async move { coordinator.acquire(job_id, Duration::from_secs(5)).await });
    tokio::time::sleep(Duration::from_millis(10)).await;
    acquire.abort();
    assert!(acquire
        .await
        .expect_err("acquisition task was aborted")
        .is_cancelled());

    // Cancellation is not claimed to synchronously release earlier planes. The independent
    // supervisor observes the dead owner and is responsible for recovery.
    harness.registry.mark_dead(job_id);
    let recovered = SyntheticWatchdog::from_harness(&harness)
        .spawn_recovery(job_id, Duration::from_millis(1))
        .await
        .expect("watchdog task");
    assert!(recovered);
    harness.assert_write_allowed();
}

#[tokio::test]
async fn ts003_process_loss_watchdog_recovers_held_lease_and_records_timing() {
    let harness = SyntheticHarness::new();
    let watchdog = SyntheticWatchdog::from_harness(&harness);
    let job_id = Uuid::new_v4();
    let outage_started = Instant::now();
    let lease = harness
        .coordinator
        .acquire(job_id, Duration::from_secs(5))
        .await
        .unwrap();
    harness.assert_write_denied();

    // Simulate process loss by dropping the opaque lease without calling release. The watchdog
    // is separate from the coordinator and clears the shared controls after owner death.
    drop(lease);
    harness.registry.mark_dead(job_id);
    assert!(watchdog
        .spawn_recovery(job_id, Duration::from_millis(1))
        .await
        .expect("watchdog task"));
    harness.assert_write_allowed();
    let elapsed = outage_started.elapsed();
    println!(
        "synthetic_watchdog_recovery_elapsed_ms={}",
        elapsed.as_millis()
    );
    assert!(
        elapsed < Duration::from_secs(30),
        "observed watchdog recovery outage exceeded the strict bound: {elapsed:?}"
    );
}

#[tokio::test]
async fn ts003_release_failure_has_no_success_evidence_and_watchdog_can_recover() {
    let harness = SyntheticHarness::new();
    let job_id = Uuid::new_v4();
    let lease = harness
        .coordinator
        .acquire(job_id, Duration::from_secs(5))
        .await
        .unwrap();
    harness
        .plane(REQUIRED_WRITER_PLANES[0])
        .set_behavior(Behavior {
            fail_release: true,
            ..Behavior::default()
        });
    assert_eq!(
        harness.coordinator.release(lease).await,
        Err(QuiescenceError::ReleaseFailed)
    );
    harness.registry.mark_dead(job_id);
    assert!(SyntheticWatchdog::from_harness(&harness)
        .spawn_recovery(job_id, Duration::from_millis(1))
        .await
        .expect("watchdog task"));
    harness.assert_write_allowed();
}
