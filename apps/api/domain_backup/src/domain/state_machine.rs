//! Pure job state-machine guard. F-15, functional-design 7.1.

use crate::domain::status::{BackupJobStatus, JobKind};

/// Allowed edges (mirrors the `backup_jobs_terminal_immutable_fn` trigger, AC12):
/// `queued -> running|failed`; `running -> failed`; `running -> incomplete` only for the
/// legacy `backup_db_slice`; `running -> succeeded` only for `backup` and `restore`;
/// `running -> recovery-required` only for `restore`. Terminal states have no edges.
pub fn is_allowed(kind: JobKind, from: BackupJobStatus, to: BackupJobStatus) -> bool {
    use BackupJobStatus::*;
    match (from, to) {
        (Queued, Running) | (Queued, Failed) | (Running, Failed) => true,
        (Running, Incomplete) => kind == JobKind::BackupDbSlice,
        (Running, Succeeded) => matches!(kind, JobKind::Backup | JobKind::Restore),
        (Running, RecoveryRequired) => kind == JobKind::Restore,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use BackupJobStatus::*;

    const KINDS: [JobKind; 3] = [JobKind::BackupDbSlice, JobKind::Backup, JobKind::Restore];

    #[test]
    fn legacy_jobs_never_reach_succeeded_or_recovery_required() {
        for from in BackupJobStatus::ALL {
            for to in [Succeeded, RecoveryRequired] {
                assert!(!is_allowed(JobKind::BackupDbSlice, from, to));
            }
        }
    }

    #[test]
    fn terminal_states_have_no_outgoing_transitions() {
        for kind in KINDS {
            for from in [Incomplete, Failed, Succeeded, RecoveryRequired] {
                for to in BackupJobStatus::ALL {
                    assert!(!is_allowed(kind, from, to), "{kind:?} {from:?} -> {to:?}");
                }
            }
        }
    }

    #[test]
    fn exactly_the_documented_edges_are_allowed_per_kind() {
        let common = [(Queued, Running), (Queued, Failed), (Running, Failed)];
        let extra = |kind: JobKind| -> Vec<(BackupJobStatus, BackupJobStatus)> {
            match kind {
                JobKind::BackupDbSlice => vec![(Running, Incomplete)],
                JobKind::Backup => vec![(Running, Succeeded)],
                JobKind::Restore => vec![(Running, Succeeded), (Running, RecoveryRequired)],
            }
        };
        for kind in KINDS {
            let allowed: Vec<_> = common.iter().copied().chain(extra(kind)).collect();
            for from in BackupJobStatus::ALL {
                for to in BackupJobStatus::ALL {
                    assert_eq!(
                        is_allowed(kind, from, to),
                        allowed.contains(&(from, to)),
                        "{kind:?} {from:?} -> {to:?}"
                    );
                }
            }
        }
    }
}
