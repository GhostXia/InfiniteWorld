//! `ModModule` adapter mounting `xingshu-pack-farm` into `xingshu_core::ModHost`
//! backed directly by `World::ledger()` (unified authoritative accounting).

use std::collections::BTreeMap;

use xingshu_core::{
    ActionPayload, ActorId, CanonicalHasher, Command, ControlToken, CoreError, EntityId, ModModule,
    PackManifest, ReceiptStatus, RequestId, ResourceId, RevealTick, VisibilityTarget, World,
    WorldTick,
};

use crate::model::{GrowthOutcome, GrowthRate, advance};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FarmPlot {
    pub owner: ActorId,
    pub resource: ResourceId,
    pub yield_amount: u64,
    pub changes: Vec<(u64, GrowthRate)>,
    pub harvested: bool,
}

/// Authoritative farm Mod that settles ripe crop harvests directly into `World::ledger()`.
#[derive(Debug, Clone)]
pub struct FarmMod {
    authority_actor: ActorId,
    authority_token: ControlToken,
    pub plots: BTreeMap<EntityId, FarmPlot>,
}

impl FarmMod {
    pub fn new(authority_actor: ActorId, authority_token: ControlToken) -> Self {
        Self {
            authority_actor,
            authority_token,
            plots: BTreeMap::new(),
        }
    }

    pub fn add_plot(&mut self, plot_id: EntityId, plot: FarmPlot) {
        self.plots.insert(plot_id, plot);
    }

    pub fn hash_into(&self, h: &mut CanonicalHasher) {
        h.update_u64(self.plots.len() as u64);
        for (eid, p) in &self.plots {
            h.update_u64(eid.0);
            h.update_u64(p.owner.0);
            h.update_str(&p.resource.0);
            h.update_u64(p.yield_amount);
            h.update_bool(p.harvested);
            h.update_u64(p.changes.len() as u64);
            for &(t, r) in &p.changes {
                h.update_u64(t);
                h.update_u64(r.value());
            }
        }
    }
}

impl ModModule for FarmMod {
    fn manifest(&self) -> PackManifest {
        PackManifest {
            id: "xingshu-pack-farm".to_string(),
            version: "0.1.0".to_string(),
            depends_on: vec![],
            incompatible_with: vec![],
            exports: vec!["farm:harvest".to_string()],
            references: vec![],
        }
    }

    fn on_tick(&mut self, tick: WorldTick, world: &mut World) -> Result<(), CoreError> {
        let cfg = world.config().clone();
        for (&plot_id, plot) in &mut self.plots {
            if plot.harvested {
                continue;
            }
            if let GrowthOutcome::Ripe(ripe_tick) = advance(&plot.changes, tick.0)?
                && ripe_tick <= tick.0
            {
                let receipt = world.submit_immediate(Command {
                    world_id: cfg.world_id.clone(),
                    branch_id: cfg.branch_id.clone(),
                    actor_id: self.authority_actor,
                    control_token: self.authority_token,
                    request_id: RequestId(format!("farm-harvest-{}-{}", plot_id.0, tick.0)),
                    due_tick: tick,
                    priority: 0,
                    payload: ActionPayload::Mint {
                        to: plot.owner,
                        resource: plot.resource.clone(),
                        amount: plot.yield_amount,
                    },
                });
                if receipt.status == ReceiptStatus::Applied {
                    plot.harvested = true;
                    world.record_scoped_fact_caused(
                        plot.owner,
                        VisibilityTarget::Actor(plot.owner),
                        RevealTick(tick.0),
                        "farm:harvested",
                        format!(
                            "plot={} res={} amt={}",
                            plot_id.0, plot.resource.0, plot.yield_amount
                        ),
                        Some(receipt.event_seq),
                    );
                }
            }
        }
        Ok(())
    }
}
