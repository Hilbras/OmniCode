//! Controller and observer roles of one terminal (spec 0054b R9–R10). One
//! client is the controller; any number are observers. Promotion demotes the
//! previous controller to observer without closing its subscription.

use serde::{Deserialize, Serialize};

/// What a client may do on a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// May send input, resize and rename.
    Controller,
    /// Read-only: receives output, cannot write.
    Observer,
}

/// Who is attached to one terminal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roles {
    controller: Option<String>,
    observers: Vec<String>,
}

impl Roles {
    pub fn new() -> Self {
        Self::default()
    }

    /// Attach a client. Asking for `Controller` when someone already is the
    /// controller demotes the newcomer to observer (use [`promote`] to take
    /// over). Returns the role actually granted.
    pub fn attach(&mut self, client: &str, role: Role) -> Role {
        if self.role_of(client).is_some() {
            return self.role_of(client).expect("checked");
        }
        match role {
            Role::Controller if self.controller.is_none() => {
                self.controller = Some(client.to_string());
                Role::Controller
            }
            _ => {
                self.observers.push(client.to_string());
                Role::Observer
            }
        }
    }

    /// Make `client` the controller. A previous controller becomes an
    /// observer (kept, subscription not closed). `None` when the client is
    /// not attached.
    pub fn promote(&mut self, client: &str) -> Option<Role> {
        if self.controller.as_deref() == Some(client) {
            return Some(Role::Controller);
        }
        let index = self.observers.iter().position(|o| o == client)?;
        self.observers.remove(index);
        if let Some(previous) = self.controller.take() {
            self.observers.insert(0, previous);
        }
        self.controller = Some(client.to_string());
        Some(Role::Controller)
    }

    /// Remove a client; the controller slot becomes free (an observer is not
    /// auto-promoted: a client asks to promote explicitly).
    pub fn detach(&mut self, client: &str) -> bool {
        if self.controller.as_deref() == Some(client) {
            self.controller = None;
            return true;
        }
        let before = self.observers.len();
        self.observers.retain(|o| o != client);
        self.observers.len() != before
    }

    pub fn role_of(&self, client: &str) -> Option<Role> {
        if self.controller.as_deref() == Some(client) {
            Some(Role::Controller)
        } else if self.observers.iter().any(|o| o == client) {
            Some(Role::Observer)
        } else {
            None
        }
    }

    pub fn controller(&self) -> Option<&str> {
        self.controller.as_deref()
    }

    pub fn observers(&self) -> &[String] {
        &self.observers
    }

    pub fn is_empty(&self) -> bool {
        self.controller.is_none() && self.observers.is_empty()
    }
}

/// Byte budget for one observer's pending output burst: once the backlog
/// stays full the observer is disconnected instead of buffering without
/// bound (spec 0054b R10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BurstBudget {
    pub capacity: usize,
    pub queued: usize,
}

/// Result of offering a burst to a subscriber.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BurstVerdict {
    /// Fits: `queued` is the new backlog.
    Accepted(usize),
    /// Over capacity: the caller must disconnect this observer.
    Disconnect,
}

impl BurstBudget {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            queued: 0,
        }
    }

    /// Offer `bytes`; a burst larger than the capacity, or one that does not
    /// fit the remaining budget, disconnects.
    pub fn offer(&mut self, bytes: usize) -> BurstVerdict {
        if bytes > self.capacity || self.queued.saturating_add(bytes) > self.capacity {
            return BurstVerdict::Disconnect;
        }
        self.queued += bytes;
        BurstVerdict::Accepted(self.queued)
    }

    /// The client drained `bytes`.
    pub fn drained(&mut self, bytes: usize) {
        self.queued = self.queued.saturating_sub(bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attach_grants_controller_first_then_observers_and_promotion_demotes() {
        let mut roles = Roles::new();
        assert_eq!(roles.attach("a", Role::Controller), Role::Controller);
        assert_eq!(roles.controller(), Some("a"));
        assert_eq!(roles.attach("b", Role::Controller), Role::Observer);
        assert_eq!(roles.attach("c", Role::Observer), Role::Observer);
        assert_eq!(roles.observers(), ["b".to_string(), "c".to_string()]);
        // Re-attach keeps the existing role.
        assert_eq!(roles.attach("a", Role::Observer), Role::Controller);

        // Promotion: c becomes controller, a is demoted to observer (kept).
        assert_eq!(roles.promote("c"), Some(Role::Controller));
        assert_eq!(roles.controller(), Some("c"));
        assert_eq!(roles.role_of("a"), Some(Role::Observer));
        assert_eq!(roles.role_of("c"), Some(Role::Controller));
        assert_eq!(roles.observers(), ["a".to_string(), "b".to_string()]);
        assert_eq!(roles.promote("c"), Some(Role::Controller));
        assert_eq!(roles.promote("nobody"), None);

        // Detaching the controller frees the slot without auto-promotion.
        assert!(roles.detach("c"));
        assert_eq!(roles.controller(), None);
        assert_eq!(roles.attach("d", Role::Controller), Role::Controller);
        assert!(!roles.detach("nobody"));
        assert!(!roles.is_empty());
    }

    #[test]
    fn burst_budget_accepts_within_capacity_and_disconnects_on_overflow() {
        let mut budget = BurstBudget::new(100);
        assert_eq!(budget.offer(60), BurstVerdict::Accepted(60));
        assert_eq!(budget.offer(50), BurstVerdict::Disconnect);
        assert_eq!(budget.offer(200), BurstVerdict::Disconnect);
        budget.drained(60);
        assert_eq!(budget.offer(100), BurstVerdict::Accepted(100));
        budget.drained(500);
        assert_eq!(budget.queued, 0);
    }
}
