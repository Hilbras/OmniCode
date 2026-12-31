//! Single-use attach tickets (spec 0054b R11): a ticket names a terminal and
//! a role, expires after a TTL and is consumed exactly once.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::controller::Role;

/// Ticket lifetime.
pub const TICKET_TTL_MS: u64 = 30_000;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Ticket {
    terminal_id: String,
    role: Role,
    expires_at_ms: i64,
}

/// What a consumed ticket grants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachGrant {
    pub terminal_id: String,
    pub role: Role,
}

/// Ticket table; tickets are opaque 64-hex strings.
#[derive(Debug, Default)]
pub struct AttachTickets {
    tickets: Mutex<HashMap<String, Ticket>>,
}

/// A 32-byte random ticket. Fails closed: a RNG error is an error, never an
/// all-zero (predictable) ticket.
fn random_ticket() -> Result<String, crate::error::PtyError> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes)
        .map_err(|error| crate::error::PtyError::Io(format!("ticket RNG failed: {error}")))?;
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    Ok(out)
}

impl AttachTickets {
    pub fn new() -> Self {
        Self::default()
    }

    /// Issue a ticket for `terminal_id` and `role`, valid for `ttl_ms`.
    pub fn issue(
        &self,
        terminal_id: &str,
        role: Role,
        ttl_ms: u64,
        now_ms: i64,
    ) -> Result<String, crate::error::PtyError> {
        let ticket = random_ticket()?;
        let mut tickets = self
            .tickets
            .lock()
            .map_err(|_| crate::error::PtyError::Io("ticket table poisoned".into()))?;
        tickets.insert(
            ticket.clone(),
            Ticket {
                terminal_id: terminal_id.to_string(),
                role,
                expires_at_ms: now_ms + ttl_ms as i64,
            },
        );
        Ok(ticket)
    }

    /// Consume a ticket: `None` when unknown, already used or expired.
    pub fn consume(&self, ticket: &str, now_ms: i64) -> Option<AttachGrant> {
        let mut tickets = self.tickets.lock().ok()?;
        let entry = tickets.remove(ticket)?;
        if entry.expires_at_ms <= now_ms {
            return None;
        }
        Some(AttachGrant {
            terminal_id: entry.terminal_id,
            role: entry.role,
        })
    }

    /// Drop expired tickets.
    pub fn purge(&self, now_ms: i64) -> usize {
        let Ok(mut tickets) = self.tickets.lock() else {
            return 0;
        };
        let before = tickets.len();
        tickets.retain(|_, ticket| ticket.expires_at_ms > now_ms);
        before - tickets.len()
    }

    pub fn len(&self) -> usize {
        self.tickets.lock().map(|t| t.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tickets_are_single_use_expiring_and_opaque() {
        let tickets = AttachTickets::new();
        let first = tickets
            .issue("term-1", Role::Observer, 30_000, 1_000)
            .expect("ticket");
        let second = tickets
            .issue("term-1", Role::Controller, 30_000, 1_000)
            .expect("ticket");
        assert_eq!(first.len(), 64);
        assert_ne!(first, second);

        let grant = tickets.consume(&first, 2_000).expect("first use");
        assert_eq!(grant.terminal_id, "term-1");
        assert_eq!(grant.role, Role::Observer);
        // Reuse is rejected.
        assert!(tickets.consume(&first, 2_000).is_none());
        // Expiry.
        assert!(tickets.consume(&second, 31_000).is_none());
        assert!(tickets.consume("bogus", 2_000).is_none());

        tickets
            .issue("term-2", Role::Observer, 1_000, 0)
            .expect("ticket");
        tickets
            .issue("term-3", Role::Observer, 10_000, 0)
            .expect("ticket");
        assert_eq!(tickets.purge(5_000), 1);
        assert_eq!(tickets.len(), 1);
    }
}
