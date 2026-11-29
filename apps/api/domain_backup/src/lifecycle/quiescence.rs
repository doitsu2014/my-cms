//! FN-002 quiescence orchestration. Controls are acquired/verified fail-closed and released in
//! reverse order. If release cannot be verified, the caller receives no success evidence and
//! must mark the service degraded. Process-death recovery requires an independent supervisor;
//! this in-process coordinator alone does not claim crash safety.

use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use uuid::Uuid;

use crate::ports::quiescence::{
    QuiescenceError, QuiescenceLease, ReleaseEvidence, WriteQuiescence, WriterControl,
    REQUIRED_WRITER_PLANES,
};

/// A compositional coordinator over one control per required writer plane.
/// The constructor rejects missing/duplicate controls; it cannot prove each concrete control
/// covers every actual writer, which remains a disposable-stack verification obligation.
pub struct QuiescenceCoordinator {
    controls: Vec<Arc<dyn WriterControl>>,
}

impl std::fmt::Debug for QuiescenceCoordinator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuiescenceCoordinator")
            .field("control_count", &self.controls.len())
            .finish_non_exhaustive()
    }
}

impl QuiescenceCoordinator {
    pub fn new(controls: Vec<Arc<dyn WriterControl>>) -> Result<Self, QuiescenceError> {
        let mut planes: Vec<&str> = controls.iter().map(|control| control.plane()).collect();
        planes.sort_unstable();
        planes.dedup();
        if planes.len() != controls.len()
            || REQUIRED_WRITER_PLANES
                .iter()
                .any(|required| !planes.contains(required))
        {
            return Err(QuiescenceError::InventoryIncomplete);
        }
        Ok(Self { controls })
    }

    fn valid_budget(budget: Duration) -> bool {
        !budget.is_zero() && budget < Duration::from_secs(30)
    }

    async fn release_controls(
        &self,
        job_id: Uuid,
        controls: &[Arc<dyn WriterControl>],
    ) -> Result<Vec<&'static str>, QuiescenceError> {
        let mut resumed = Vec::with_capacity(controls.len());
        let mut failed = false;
        for control in controls.iter().rev() {
            match control.release(job_id).await {
                Ok(()) => resumed.push(control.plane()),
                Err(_) => failed = true,
            }
        }
        if failed {
            Err(QuiescenceError::ReleaseFailed)
        } else {
            Ok(resumed)
        }
    }
}

#[async_trait]
impl WriteQuiescence for QuiescenceCoordinator {
    async fn acquire(
        &self,
        job_id: Uuid,
        budget: Duration,
    ) -> Result<QuiescenceLease, QuiescenceError> {
        if !Self::valid_budget(budget) {
            return Err(QuiescenceError::InvalidBudget);
        }
        // Start the outage clock before acquisition so admission/fence setup is not excluded
        // from the strict limit. This is conservative when a fence is applied later.
        let started = Instant::now();
        let deadline = tokio::time::Instant::now() + budget;
        let mut acquired: Vec<Arc<dyn WriterControl>> = Vec::new();

        for control in &self.controls {
            if tokio::time::Instant::now() >= deadline {
                return Err(self
                    .release_controls(job_id, &acquired)
                    .await
                    .err()
                    .unwrap_or(QuiescenceError::Timeout));
            }
            // A control may apply a fence before returning an error or being cancelled.
            // Include every attempted control in cleanup; release must be idempotent.
            acquired.push(control.clone());
            match tokio::time::timeout_at(deadline, control.acquire(job_id)).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => {
                    return Err(self
                        .release_controls(job_id, &acquired)
                        .await
                        .err()
                        .unwrap_or(QuiescenceError::AcquireFailed));
                }
                Err(_) => {
                    return Err(self
                        .release_controls(job_id, &acquired)
                        .await
                        .err()
                        .unwrap_or(QuiescenceError::Timeout));
                }
            }
        }

        for control in &self.controls {
            if tokio::time::Instant::now() >= deadline {
                return Err(self
                    .release_controls(job_id, &acquired)
                    .await
                    .err()
                    .unwrap_or(QuiescenceError::Timeout));
            }
            match tokio::time::timeout_at(deadline, control.verify_held(job_id)).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => {
                    return Err(self
                        .release_controls(job_id, &acquired)
                        .await
                        .err()
                        .unwrap_or(QuiescenceError::VerifyFailed));
                }
                Err(_) => {
                    return Err(self
                        .release_controls(job_id, &acquired)
                        .await
                        .err()
                        .unwrap_or(QuiescenceError::Timeout));
                }
            }
        }

        // Guard the very rare scheduling overrun as well as each individual operation.
        if started.elapsed() >= budget {
            return Err(self
                .release_controls(job_id, &acquired)
                .await
                .err()
                .unwrap_or(QuiescenceError::Timeout));
        }
        Ok(QuiescenceLease::new(
            job_id,
            self.controls
                .iter()
                .map(|control| control.plane())
                .collect(),
            started,
            budget,
        ))
    }

    async fn verify_held(&self, lease: &QuiescenceLease) -> Result<(), QuiescenceError> {
        let expected: Vec<&str> = self
            .controls
            .iter()
            .map(|control| control.plane())
            .collect();
        if lease.acquired_planes().len() != expected.len()
            || expected
                .iter()
                .any(|plane| !lease.acquired_planes().contains(plane))
        {
            return Err(QuiescenceError::InvalidLease);
        }
        for control in &self.controls {
            control
                .verify_held(lease.job_id())
                .await
                .map_err(|_| QuiescenceError::VerifyFailed)?;
        }
        Ok(())
    }

    async fn release(&self, lease: QuiescenceLease) -> Result<ReleaseEvidence, QuiescenceError> {
        let expected: Vec<&str> = self
            .controls
            .iter()
            .map(|control| control.plane())
            .collect();
        if lease.acquired_planes().len() != expected.len()
            || expected
                .iter()
                .any(|plane| !lease.acquired_planes().contains(plane))
        {
            return Err(QuiescenceError::InvalidLease);
        }
        let resumed = self
            .release_controls(lease.job_id(), &self.controls)
            .await?;
        let outage = lease.outage_elapsed();
        if outage >= lease.outage_budget() || outage >= Duration::from_secs(30) {
            return Err(QuiescenceError::OutageBoundExceeded);
        }
        Ok(ReleaseEvidence {
            job_id: lease.job_id(),
            resumed_planes: resumed,
            outage_millis: outage.as_millis(),
        })
    }
}
