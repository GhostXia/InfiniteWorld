//! Independent farm rule pack (M3).
//!
//! Decoupled from `xingshu-core` (E18) so worlds without farming can run cleanly.

pub mod mod_adapter;
pub mod model;
pub mod repair;
pub mod store;

pub use mod_adapter::{FarmMod, FarmPlot};
pub use model::{
    GrowthOutcome, GrowthRate, MATURITY_UNITS, advance, reference_advance, resolve_simultaneous,
};
pub use repair::{FarmField, FixResult, REPAIR_WINDOW_END, REPAIR_WINDOW_START};
pub use store::{FARM_SAVE_FORMAT_VERSION, FarmSnapshot};
