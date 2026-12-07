// SPDX-License-Identifier: AGPL-3.0-only
//! Port of src/core/execution/nation/NationAttackBehavior.ts (part: v0.37 opportunities): weak neighbors, idle spawns, rich targets.
//! Upstream: OpenFrontIO (© OpenFront and Contributors), translated to Rust.

use super::*;

/// Most troops, as a share of ours at home, a bordering enemy may have for a crush below our ratios.
fn crush_target_troop_share(difficulty: Difficulty) -> Option<f64> {
    match difficulty {
        Difficulty::Medium => Some(0.05),
        Difficulty::Hard => Some(0.1),
        Difficulty::Impossible => Some(0.15),
        Difficulty::Easy => None,
    }
}

/// A crush sends this many times the most troops such an enemy may have.
const CRUSH_STACK: f64 = 2.0;

/// Seconds after spawn a bordering enemy may idle on its spawn before we take it.
fn idle_spawn_grace_seconds(difficulty: Difficulty) -> Option<f64> {
    match difficulty {
        Difficulty::Medium => Some(6.0),
        Difficulty::Hard => Some(4.0),
        Difficulty::Impossible => Some(2.0),
        Difficulty::Easy => None,
    }
}

/// Seconds after spawn until which idle spawns are watched.
const IDLE_SPAWN_WATCH_SECONDS: f64 = 30.0;

/// `INSTANT_CONQUEST_TILES` of `AttackExecution`.
const INSTANT_CONQUEST_TILES: usize = 100;

/// Players already pressing a target that keep us from joining a crown, victim or rich-target attack.
const MAX_PILE_ON_ATTACKERS: usize = 2;

/// Hydrogen bombs' worth of gold that makes a much smaller enemy worth conquering.
fn rich_target_hydros(difficulty: Difficulty) -> Option<i64> {
    match difficulty {
        Difficulty::Hard => Some(2),
        Difficulty::Impossible => Some(1),
        _ => None,
    }
}

/// Most troops and land, as a share of ours, a rich enemy may have.
const RICH_TARGET_SHARE: f64 = 0.5;

impl AiAttackBehavior {
    /// `crushWeakNeighbor`: attacks the weakest bordering enemy we vastly outnumber; enemies come sorted by troops.
    pub(super) fn crush_weak_neighbor(
        &mut self,
        game: &mut GameImpl,
        bordering_enemies: &[SmallId],
    ) -> bool {
        let Some(share) = crush_target_troop_share(game.config().game_config().difficulty) else {
            return false;
        };
        let max_target_troops = self.home_troops(game) * share;
        let attacking: Vec<SmallId> = game
            .player(self.player)
            .outgoing_attacks()
            .iter()
            .map(|&a| game.attack(a).target())
            .collect();
        for &enemy in bordering_enemies {
            if game.player(enemy).troops() > max_target_troops {
                return false;
            }
            if game.player(enemy).player_type() == PlayerType::Bot
                || attacking.contains(&enemy)
                || !self.borders_by_land(game, enemy)
                || !self.should_attack(game, enemy)
            {
                continue;
            }
            return self.send_land_attack(game, enemy, Some(max_target_troops * CRUSH_STACK), None);
        }
        false
    }

    /// `strikeIdleSpawn`: team games, takes a bordering enemy still idle on its spawn past the grace.
    pub fn strike_idle_spawn(&mut self, game: &mut GameImpl) -> bool {
        let gc = game.config().game_config();
        let (difficulty, mode) = (gc.difficulty, gc.game_mode);
        let Some(grace) = idle_spawn_grace_seconds(difficulty) else {
            return false;
        };
        if mode != GameMode::Team {
            return false;
        }
        let elapsed = game.elapsed_game_seconds();
        if elapsed < grace || elapsed > IDLE_SPAWN_WATCH_SECONDS {
            return false;
        }
        for target in game.players() {
            if target == self.player
                || game.player(target).player_type() == PlayerType::Bot
                || game.player(target).num_tiles_owned() >= INSTANT_CONQUEST_TILES
                || self.is_friendly(game, target)
                || game.player(target).outgoing_attacks().iter().any(|&a| {
                    let t = game.attack(a).target();
                    t == 0 || t == self.player
                })
                || game
                    .player(self.player)
                    .outgoing_attacks()
                    .iter()
                    .any(|&a| game.attack(a).target() == target)
                || !game.player(target).shares_border_with(self.player)
            {
                continue;
            }
            let troops = f64::max(1.0, (self.home_troops(game) / 100.0).floor());
            return self.send_land_attack(game, target, Some(troops), Some(target));
        }
        false
    }

    /// `isPiledOn`: whether enough others (bots aside) already press target.
    pub(super) fn is_piled_on(&self, game: &GameImpl, target: SmallId) -> bool {
        let mut attackers: Vec<SmallId> = Vec::new();
        for a in game.player(target).incoming_attacks() {
            let attacker = game.attack(a).attacker();
            if attacker == self.player || game.player(attacker).player_type() == PlayerType::Bot {
                continue;
            }
            if !attackers.contains(&attacker) {
                attackers.push(attacker);
            }
        }
        attackers.len() >= MAX_PILE_ON_ATTACKERS
    }

    /// `boatTargets`: owners of the tiles our boats sail to.
    pub(super) fn boat_targets(&self, game: &GameImpl) -> Vec<SmallId> {
        let mut targets = Vec::new();
        for boat in game.player(self.player).units_of(UnitType::TransportShip) {
            if let Some(dst) = game.unit_any(boat).target_tile() {
                targets.push(game.owner_id(dst));
            }
        }
        targets
    }

    /// `findRichTarget`: the richest much smaller enemy in reach holding more gold than us (Hard and Impossible).
    pub(super) fn find_rich_target(
        &mut self,
        game: &mut GameImpl,
        bordering_enemies: &[SmallId],
    ) -> Option<SmallId> {
        let hydros = rich_target_hydros(game.config().game_config().difficulty)?;
        let hydro_cost = game
            .player(self.player)
            .unit_cost(UnitType::HydrogenBomb, 0);
        let our_gold = game.player(self.player).gold();
        let min_gold = hydro_cost * hydros;
        let min_target_gold = our_gold.max(min_gold);
        let max_troops = self.troops(game) * RICH_TARGET_SHARE;
        let max_tiles = game.player(self.player).num_tiles_owned() as f64 * RICH_TARGET_SHARE;
        let range = self.max_boat_route(game);
        let ours = game.player(self.player).largest_cluster_bounding_box;
        let ffa = self.is_ffa(game);
        let mut boarded: Option<Vec<SmallId>> = None;
        let mut candidates: Vec<SmallId> = Vec::new();
        for p in game.players() {
            let pl = game.player(p);
            if p == self.player
                || pl.player_type() == PlayerType::Bot
                || self.is_friendly(game, p)
                || pl.gold() < min_target_gold
                || pl.troops() > max_troops
                || pl.num_tiles_owned() as f64 > max_tiles
                || (ffa && self.is_piled_on(game, p))
            {
                continue;
            }
            if self.borders_by_land(game, p) {
                candidates.push(p);
                continue;
            }
            if !bordering_enemies.contains(&p)
                && box_gap(ours, game.player(p).largest_cluster_bounding_box) > range
            {
                continue;
            }
            let boarded = boarded.get_or_insert_with(|| self.boat_targets(game));
            if !boarded.contains(&p) {
                candidates.push(p);
            }
        }
        candidates.sort_by_key(|&p| std::cmp::Reverse(game.player(p).gold()));
        candidates.into_iter().find(|&p| self.can_reach(game, p))
    }
}
