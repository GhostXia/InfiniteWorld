//! `ModModule` adapter mounting `xingshu-pack-econ` into `xingshu_core::ModHost`
//! backed directly by `World::ledger()` (unified authoritative accounting).

use std::collections::BTreeSet;

use xingshu_core::{
    ActionPayload, ActorId, BusinessEvent, CanonicalHasher, Command, ControlToken, CoreError,
    ErrorCode, ModModule, PackManifest, ReceiptStatus, RequestId, ResourceId, RevealTick,
    VisibilityTarget, World, WorldTick,
};

/// Guild treasury Mod whose funds live directly inside `World::ledger()` under `treasury_actor`.
#[derive(Debug, Clone)]
pub struct EconMod {
    pub treasury_actor: ActorId,
    treasury_token: ControlToken,
    pub resource: ResourceId,
    pub daily_cap: u64,
    pub daily_spent: u64,
    pub multisig_threshold: usize,
    pub day_length_ticks: u64,
    last_day_index: u64,
}

impl EconMod {
    pub fn new(
        treasury_actor: ActorId,
        treasury_token: ControlToken,
        resource: ResourceId,
        daily_cap: u64,
        multisig_threshold: usize,
        day_length_ticks: u64,
    ) -> Result<Self, CoreError> {
        if multisig_threshold == 0 || day_length_ticks == 0 {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "multisig_threshold and day_length_ticks must be >= 1",
            ));
        }
        Ok(Self {
            treasury_actor,
            treasury_token,
            resource,
            daily_cap,
            daily_spent: 0,
            multisig_threshold,
            day_length_ticks,
            last_day_index: 0,
        })
    }

    pub fn hash_into(&self, h: &mut CanonicalHasher) {
        h.update_u64(self.treasury_actor.0);
        h.update_str(&self.resource.0);
        h.update_u64(self.daily_cap);
        h.update_u64(self.daily_spent);
        h.update_u64(self.multisig_threshold as u64);
        h.update_u64(self.last_day_index);
    }

    fn parse_payout_payload(payload: &str) -> Option<(ActorId, u64, BTreeSet<ActorId>)> {
        let mut to = None;
        let mut amt = None;
        let mut signers = BTreeSet::new();
        for part in payload.split(',') {
            let (k, v) = part.split_once('=')?;
            match k {
                "to" => to = Some(ActorId(v.parse().ok()?)),
                "amt" => amt = Some(v.parse().ok()?),
                "signers" => {
                    for s in v.split('|').filter(|s| !s.is_empty()) {
                        signers.insert(ActorId(s.parse().ok()?));
                    }
                }
                _ => {}
            }
        }
        Some((to?, amt?, signers))
    }
}

impl ModModule for EconMod {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: "xingshu-pack-econ".to_string(),
            version: "0.1.0".to_string(),
            depends_on: vec![],
            incompatible_with: vec![],
            exports: vec!["econ:treasury".to_string()],
            references: vec![],
        }
    }

    fn on_tick(&mut self, tick: WorldTick, _world: &mut World) -> Result<(), CoreError> {
        let day = tick.0 / self.day_length_ticks;
        if day > self.last_day_index {
            self.last_day_index = day;
            self.daily_spent = 0;
        }
        Ok(())
    }

    fn on_event(&mut self, event: &BusinessEvent, world: &mut World) -> Result<(), CoreError> {
        if event.kind != "custom"
            || event.meta.get("mod_id").map(String::as_str) != Some("xingshu-pack-econ")
            || event.meta.get("op").map(String::as_str) != Some("payout")
        {
            return Ok(());
        }
        let Some(payload) = event.meta.get("payload") else {
            return Ok(());
        };
        let Some((to, amount, signers)) = Self::parse_payout_payload(payload) else {
            return Err(CoreError::new(
                ErrorCode::InvalidInput,
                "invalid econ payout payload",
            ));
        };
        if signers.len() < self.multisig_threshold {
            return Err(CoreError::new(
                ErrorCode::Unauthorized,
                format!(
                    "multisig requires {} unique signers, got {}",
                    self.multisig_threshold,
                    signers.len()
                ),
            ));
        }
        if self.daily_spent.saturating_add(amount) > self.daily_cap {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                "econ treasury daily cap exceeded",
            ));
        }
        let avail = world
            .ledger()
            .balance(self.treasury_actor, &self.resource)
            .available();
        if avail < amount {
            return Err(CoreError::new(
                ErrorCode::InsufficientAvailable,
                "econ treasury ledger balance insufficient",
            ));
        }

        let cfg = world.config().clone();
        let receipt = world.submit_immediate(Command {
            world_id: cfg.world_id,
            branch_id: cfg.branch_id,
            actor_id: self.treasury_actor,
            control_token: self.treasury_token,
            request_id: RequestId(format!("econ-payout-{}", event.event_seq.0)),
            due_tick: world.now(),
            priority: 0,
            payload: ActionPayload::Transfer {
                to,
                resource: self.resource.clone(),
                amount,
            },
        });
        if receipt.status == ReceiptStatus::Applied {
            self.daily_spent += amount;
            world.record_scoped_fact_caused(
                self.treasury_actor,
                VisibilityTarget::Group(BTreeSet::from([self.treasury_actor, to])),
                RevealTick(world.now().0),
                "econ:payout_executed",
                format!("to={} res={} amt={}", to.0, self.resource.0, amount),
                Some(event.event_seq),
            );
        }
        Ok(())
    }
}
