//! Decoupled intelligence, messaging, interception, and rumor propagation pack (R40).
//!
//! Separates authoritative truth from what an actor actually receives:
//! - Messages cannot be read before `reveal_tick`.
//! - Intercepted messages never reach the original recipient.
//! - Forwarded messages record hop count and sender attribution.
//! - Receiver projections NEVER expose the internal `is_truth` audit flag (E15, R40).

use std::collections::BTreeMap;

use xingshu_core::{ActorId, CoreError, ErrorCode, RevealTick, WorldTick};

/// Authoritative message record stored in the intel channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntelMessage {
    pub id: u64,
    pub sender: ActorId,
    pub recipient: ActorId,
    pub reveal_tick: RevealTick,
    pub content: String,
    pub hops: u32,
    pub intercepted: bool,
    /// Authoritative ground truth flag; hidden from `VisibleMessage` projections!
    is_truth: bool,
}

/// Safe projection delivered to the recipient (no ground-truth leak — E15, R40).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleMessage {
    pub id: u64,
    pub sender: ActorId,
    pub reveal_tick: RevealTick,
    pub content: String,
    pub hops: u32,
}

/// Deterministic message channel supporting send, intercept, forward, and filtered inbox.
#[derive(Debug, Clone, Default)]
pub struct IntelChannel {
    next_id: u64,
    messages: BTreeMap<u64, IntelMessage>,
}

impl IntelChannel {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            messages: BTreeMap::new(),
        }
    }

    pub fn send(
        &mut self,
        sender: ActorId,
        recipient: ActorId,
        reveal_tick: RevealTick,
        content: impl Into<String>,
        is_truth: bool,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.messages.insert(
            id,
            IntelMessage {
                id,
                sender,
                recipient,
                reveal_tick,
                content: content.into(),
                hops: 0,
                intercepted: false,
                is_truth,
            },
        );
        id
    }

    /// Intercept an in-flight message before its `reveal_tick` so the recipient never learns it.
    pub fn intercept(&mut self, msg_id: u64, now: WorldTick) -> Result<(), CoreError> {
        let msg = self.messages.get_mut(&msg_id).ok_or_else(|| {
            CoreError::new(
                ErrorCode::UnknownEntity,
                format!("message {msg_id} not found"),
            )
        })?;
        if now.0 >= msg.reveal_tick.0 {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "cannot intercept message already revealed",
            ));
        }
        msg.intercepted = true;
        Ok(())
    }

    /// Forward (and optionally alter) a message, incrementing hop count and attributing sender.
    pub fn forward(
        &mut self,
        original_id: u64,
        forwarder: ActorId,
        new_recipient: ActorId,
        reveal_tick: RevealTick,
        new_content: Option<String>,
    ) -> Result<u64, CoreError> {
        let orig = self.messages.get(&original_id).ok_or_else(|| {
            CoreError::new(
                ErrorCode::UnknownEntity,
                format!("message {original_id} not found"),
            )
        })?;
        let (content, is_truth) = match new_content {
            Some(c) => (c, false),
            None => (orig.content.clone(), orig.is_truth),
        };
        let hops = orig.hops + 1;
        let id = self.next_id;
        self.next_id += 1;
        self.messages.insert(
            id,
            IntelMessage {
                id,
                sender: forwarder,
                recipient: new_recipient,
                reveal_tick,
                content,
                hops,
                intercepted: false,
                is_truth,
            },
        );
        Ok(id)
    }

    /// Return recipient-visible messages revealed at or before `now` and not intercepted.
    pub fn inbox(&self, recipient: ActorId, now: WorldTick) -> Vec<VisibleMessage> {
        let mut out: Vec<VisibleMessage> = self
            .messages
            .values()
            .filter(|m| m.recipient == recipient && !m.intercepted && m.reveal_tick.0 <= now.0)
            .map(|m| VisibleMessage {
                id: m.id,
                sender: m.sender,
                reveal_tick: m.reveal_tick,
                content: m.content.clone(),
                hops: m.hops,
            })
            .collect();
        out.sort_by_key(|m| (m.reveal_tick.0, m.id));
        out
    }

    /// Audit-only helper (never exposed via player protocol) to inspect ground truth.
    pub fn audit_is_truth(&self, msg_id: u64) -> Option<bool> {
        self.messages.get(&msg_id).map(|m| m.is_truth)
    }
}
