// SPDX-License-Identifier: AGPL-3.0-only
//! Port of src/core/execution/CrowdControlExecution.ts: viewer-bought effects, ported only as far as games without `crowdControl`.
//! Upstream: OpenFrontIO (© OpenFront and Contributors), translated to Rust.

use crate::Execution::Execution::Execution;
use crate::Game::Game::Tick;
use crate::Game::GameImpl::GameImpl;

/// `CrowdControlExecution`: inert unless the game enables Crowd Control, whose effects are not ported.
pub struct CrowdControlExecution {
    effect: String,
}

impl CrowdControlExecution {
    /// `new CrowdControlExecution(gameID, player, effect, seed, durationSec, stop)`; only the effect matters here.
    pub fn new(effect: String) -> Self {
        Self { effect }
    }
}

impl Execution for CrowdControlExecution {
    fn init(&mut self, game: &mut GameImpl, _ticks: Tick) {
        // Upstream warns and stays inactive in a game without crowdControl (every public game).
        if !game.config().game_config().crowd_control {
            return;
        }
        panic!(
            "not ported: Crowd Control effect {} (gameConfig.crowdControl)",
            self.effect
        );
    }

    fn tick(&mut self, _game: &mut GameImpl, _ticks: Tick) {}

    fn is_active(&self) -> bool {
        false
    }

    fn active_during_spawn_phase(&self) -> bool {
        false
    }
}
