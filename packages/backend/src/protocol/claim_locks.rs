//! Per-ticket claim locks whose registry entries disappear once idle.
//!
//! A remote entitlement claim is a check-then-act sequence, so claims on one
//! issued ticket serialize on a per-ticket lock (`specs/authorization.md`,
//! AUTH-005). The registry keeps only a [`Weak`] reference per ticket: the
//! claim task holds the strong reference for its critical section and the
//! entry removes itself when the last claim releases, so a node that has
//! served many tickets holds one entry per claim in flight instead of one per
//! ticket it has ever claimed.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard, Weak},
};

use tokio::sync::{Mutex as AsyncMutex, MutexGuard as AsyncMutexGuard};

type Entries = Mutex<HashMap<String, Weak<TicketLock>>>;

/// Per-ticket claim locks, shared by every clone of the owning handler.
#[derive(Clone, Default)]
pub(crate) struct ClaimLocks {
    entries: Arc<Entries>,
}

/// Handle to one ticket's claim lock.
///
/// Holding the handle keeps the registry entry alive, so a second claim on the
/// same ticket takes over this very lock instead of creating a new one.
pub(crate) struct ClaimLock(Arc<TicketLock>);

struct TicketLock {
    lock: AsyncMutex<()>,
    entries: Arc<Entries>,
    ticket_id: String,
}

impl Drop for TicketLock {
    fn drop(&mut self) {
        let mut entries = lock_entries(&self.entries);
        let registered = entries
            .get(&self.ticket_id)
            .is_some_and(|weak| std::ptr::eq(weak.as_ptr(), self as *const Self));
        if registered {
            entries.remove(&self.ticket_id);
        }
    }
}

/// The registry lock is only ever held for map operations, never across an
/// await, so a std mutex is enough and its poisoning is unreachable in practice.
fn lock_entries(entries: &Entries) -> MutexGuard<'_, HashMap<String, Weak<TicketLock>>> {
    entries
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl ClaimLocks {
    /// Lock handle for `ticket_id`, created when no claim holds one.
    pub(crate) fn acquire(&self, ticket_id: &str) -> ClaimLock {
        let mut entries = lock_entries(&self.entries);
        if let Some(held) = entries.get(ticket_id).and_then(Weak::upgrade) {
            return ClaimLock(held);
        }
        let ticket_lock = Arc::new(TicketLock {
            lock: AsyncMutex::new(()),
            entries: self.entries.clone(),
            ticket_id: ticket_id.to_owned(),
        });
        entries.insert(ticket_id.to_owned(), Arc::downgrade(&ticket_lock));
        ClaimLock(ticket_lock)
    }

    /// Number of tickets with a claim lock alive.
    pub(crate) fn count(&self) -> usize {
        lock_entries(&self.entries).len()
    }
}

impl ClaimLock {
    /// Wait for the per-ticket critical section.
    pub(crate) async fn lock(&self) -> AsyncMutexGuard<'_, ()> {
        self.0.lock.lock().await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use super::ClaimLocks;

    #[tokio::test]
    async fn entries_disappear_after_each_claim_completes() {
        let locks = ClaimLocks::default();
        for ticket in 0..64 {
            let handle = locks.acquire(&format!("ticket-{ticket}"));
            let guard = handle.lock().await;
            assert_eq!(locks.count(), 1, "the claim in flight owns the only entry");
            drop(guard);
            drop(handle);
            assert_eq!(
                locks.count(),
                0,
                "a completed claim on ticket {ticket} must leave no entry behind"
            );
        }
    }

    #[tokio::test]
    async fn entries_track_claims_in_flight_only() {
        let locks = ClaimLocks::default();
        let first = locks.acquire("ticket-a");
        let second = locks.acquire("ticket-b");
        assert_eq!(locks.count(), 2, "one entry per claim in flight");
        drop(first);
        assert_eq!(locks.count(), 1, "a finished claim takes its entry with it");
        drop(second);
        assert_eq!(locks.count(), 0);
    }

    #[tokio::test]
    async fn a_waiting_claimant_shares_the_held_lock() {
        let locks = ClaimLocks::default();
        let holder = locks.acquire("ticket");
        let waiter = locks.acquire("ticket");
        assert!(
            Arc::ptr_eq(&holder.0, &waiter.0),
            "a second claimant must receive the lock the holder already owns"
        );
        drop(holder);
        assert_eq!(
            locks.count(),
            1,
            "the waiting claim keeps the shared entry alive"
        );
        drop(waiter);
        assert_eq!(locks.count(), 0, "the last claim releases the entry");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn contention_never_yields_two_locks_for_one_ticket() {
        let locks = ClaimLocks::default();
        let inside = Arc::new(AtomicUsize::new(0));
        let mut claims = Vec::new();
        for _ in 0..32 {
            let locks = locks.clone();
            let inside = inside.clone();
            claims.push(tokio::spawn(async move {
                for _ in 0..16 {
                    let handle = locks.acquire("ticket");
                    let _guard = handle.lock().await;
                    assert_eq!(
                        inside.fetch_add(1, Ordering::SeqCst),
                        0,
                        "two claims entered one ticket's critical section"
                    );
                    tokio::task::yield_now().await;
                    inside.fetch_sub(1, Ordering::SeqCst);
                }
            }));
        }
        for claim in claims {
            claim.await.expect("claim task must not panic");
        }
        assert_eq!(locks.count(), 0, "every claim released its entry");
    }
}
