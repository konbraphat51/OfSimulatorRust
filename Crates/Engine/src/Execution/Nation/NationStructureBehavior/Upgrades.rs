// SPDX-License-Identifier: AGPL-3.0-only
//! Port of src/core/execution/nation/NationStructureBehavior.ts (part: upgrades): structure upgrades.
//! Upstream: OpenFrontIO (© OpenFront and Contributors), translated to Rust.

use super::*;

impl NationStructureBehavior {
    /// Tries to upgrade an existing structure when the density threshold is exceeded.
    pub(super) fn maybe_upgrade_structure(
        &mut self,
        game: &mut GameImpl,
        t: UnitType,
        structures: &[UnitId],
    ) -> bool {
        if game.has(Change::NationNukes6518) {
            if t == UnitType::SAMLauncher && Self::is_hard_or_impossible(game) {
                return self.upgrade_sam(game);
            }
            let rooms = self.level_rooms(game, structures);
            let open: Vec<UnitId> = structures
                .iter()
                .zip(&rooms)
                .filter(|(_, room)| **room > 0.0)
                .map(|(&s, _)| s)
                .collect();
            let Some(best) = self.find_best_structure_to_upgrade(game, &open) else {
                return false;
            };
            let room = rooms[structures.iter().position(|&s| s == best).expect("listed")];
            return self.upgrade_structure(game, Some(best), room);
        }
        if game.has(Change::NationsLikeHumans5899) {
            let best = self.find_best_structure_to_upgrade(game, structures);
            return self.upgrade_structure(game, best, f64::INFINITY);
        }
        if self.get_total_structure_density(game) <= UPGRADE_DENSITY_THRESHOLD {
            return false;
        }
        if structures.is_empty() {
            return false;
        }
        if let Some(structure) = self.find_best_structure_to_upgrade(game, structures) {
            self.log.queue(
                game,
                self.player,
                Decision::Upgrade {
                    unit: structure,
                    amount: 1,
                },
            );
            return true;
        }
        false
    }

    pub(super) fn upgrade_structure(
        &mut self,
        game: &mut GameImpl,
        structure: Option<UnitId>,
        max_levels: f64,
    ) -> bool {
        let Some(structure) = structure else {
            return false;
        };
        // canUpgradeUnit was already checked by the caller and is checked again in UpgradeStructureExecution.
        let amount = self.upgrade_amount(game, game.unit_any(structure).unit_type());
        let amount = (amount as f64).min(max_levels) as u32;
        self.log.queue(
            game,
            self.player,
            Decision::Upgrade {
                unit: structure,
                amount,
            },
        );
        true
    }

    /// One level, or as many as the gold beyond the save-up target pays for and the structure ratios ask for.
    pub(super) fn upgrade_amount(&self, game: &GameImpl, t: UnitType) -> u32 {
        let difficulty = Self::difficulty(game);
        // Cities set the ratios, so only gold limits them.
        let due = if t == UnitType::City {
            f64::INFINITY
        } else {
            self.levels_due(
                game,
                t,
                self.city_count(game),
                self.shared_water_components.is_some(),
            )
        };
        let mut max_at_once = max_upgrades_at_once(difficulty);
        if game.has(Change::NationNukes6518) {
            max_at_once = max_at_once.min(MAX_UPGRADE_AMOUNT);
        }
        let max = f64::min(max_at_once, due);
        let mut spare = self.spendable_gold(game) - self.get_save_up_target(game);
        let mut amount = 0.0;
        while amount < max {
            let cost = self.cost_extra(game, t, amount as i64);
            if cost > spare {
                break;
            }
            spare -= cost;
            amount += 1.0;
        }
        f64::max(1.0, amount) as u32
    }

    /// Whether to upgrade a SAM instead of building one, because SAMs already cover every structure.
    pub(super) fn should_upgrade_sam_instead(&self, game: &GameImpl) -> bool {
        let chance = sam_upgrade_when_covered_chance(Self::difficulty(game));
        let sams = game.player(self.player).units_of(UnitType::SAMLauncher);
        if chance == 0.0 || sams.is_empty() {
            return false;
        }
        for unit in game
            .player(self.player)
            .units_of_types(&SAM_PROTECTED_TYPES)
        {
            if !Self::is_covered_by_sam(game, game.unit_any(unit).tile, &sams) {
                return false;
            }
        }
        if game.has(Change::NationNukes6518) && self.covers_land_with_sams(game) {
            let samples = rand_territory_tile_array(
                &mut self.rnd(),
                game,
                self.player,
                SAM_LAND_COVER_SAMPLES,
            );
            if samples
                .iter()
                .any(|&tile| !Self::is_covered_by_sam(game, tile, &sams))
            {
                return false;
            }
        }
        chance == 100.0 || self.rnd().next_int(0.0, 100.0) < chance
    }

    /// Whether one of the SAMs covers the tile.
    pub(super) fn is_covered_by_sam(game: &GameImpl, tile: TileRef, sams: &[UnitId]) -> bool {
        let config = game.config();
        sams.iter().any(|&sam| {
            let sam_unit = game.unit_any(sam);
            let range = config.sam_range(sam_unit.level as f64);
            game.map.euclidean_dist_squared(tile, sam_unit.tile) as f64 <= range * range
        })
    }

    /// The upgradable SAM below `below_level` with the most structure levels in range, i.e. the likeliest nuke target.
    pub(super) fn sam_protecting_most(&self, game: &GameImpl, below_level: f64) -> Option<UnitId> {
        let config = game.config();
        let protectable = game
            .player(self.player)
            .units_of_types(&SAM_PROTECTED_TYPES);
        let mut best: Option<UnitId> = None;
        // With a level cap, skip SAMs that guard nothing.
        let mut best_levels = if below_level == f64::INFINITY {
            -1.0
        } else {
            0.0
        };
        for sam in game.player(self.player).units_of(UnitType::SAMLauncher) {
            if game.unit_any(sam).level as f64 >= below_level {
                continue;
            }
            if !game.player(self.player).can_upgrade_unit(sam) {
                continue;
            }
            let sam_unit = game.unit_any(sam);
            let range = config.sam_range(sam_unit.level as f64);
            let range_squared = range * range;
            let mut levels = 0.0;
            for &unit in &protectable {
                let u = game.unit_any(unit);
                if game.map.euclidean_dist_squared(u.tile, sam_unit.tile) as f64 <= range_squared {
                    levels += u.level as f64;
                }
            }
            if levels > best_levels {
                best = Some(sam);
                best_levels = levels;
            }
        }
        best
    }

    /// `isMirvWorthSavingFor`, computed once per tick.
    pub(super) fn is_mirv_worth_saving_for_memo(&self, game: &GameImpl) -> bool {
        let tick = game.ticks();
        if let Some((t, worth)) = self.mirv_worth_saving_memo.get()
            && t == tick
        {
            return worth;
        }
        let worth = is_mirv_worth_saving_for(game, self.player);
        self.mirv_worth_saving_memo.set(Some((tick, worth)));
        worth
    }

    /// Structure count (levels ignored) per owned tile.
    pub(super) fn get_total_structure_density(&self, game: &GameImpl) -> f64 {
        let player = game.player(self.player);
        let tiles_owned = player.num_tiles_owned();
        if tiles_owned > 0 {
            let types: &[UnitType] = if game.has(Change::NationsLikeHumans5899) {
                &DENSITY_STRUCTURE_TYPES
            } else {
                STRUCTURES
            };
            player.units_of_types(types).len() as f64 / tiles_owned as f64
        } else {
            0.0
        }
    }

    /// The best structure to upgrade: preferably one protected by a SAM; in 50% of cases the 2nd or 3rd best.
    pub(super) fn find_best_structure_to_upgrade(
        &self,
        game: &GameImpl,
        structures: &[UnitId],
    ) -> Option<UnitId> {
        if structures.is_empty() {
            return None;
        }
        let player = game.player(self.player);

        let upgradable: Vec<UnitId> = structures
            .iter()
            .copied()
            .filter(|&s| player.can_upgrade_unit(s))
            .collect();
        if upgradable.is_empty() {
            return None;
        }

        // Based on difficulty, a chance to just pick a random structure.
        let random_chance = match Self::difficulty(game) {
            Difficulty::Easy => 70.0,
            Difficulty::Medium => 40.0,
            Difficulty::Hard => 25.0,
            Difficulty::Impossible => 10.0,
        };

        if self.rnd().next_int(0.0, 100.0) < random_chance {
            return Some(*self.rnd().rand_element(&upgradable));
        }

        let sam_launchers = player.units_of(UnitType::SAMLauncher);

        // Score each structure by SAM protection.
        let mut scored: Vec<(UnitId, f64)> = Vec::new();
        for &structure in &upgradable {
            let mut score = 0.0;
            for &sam in &sam_launchers {
                let sam_unit = game.unit_any(sam);
                let sam_range = game.config().sam_range(sam_unit.level as f64);
                let sam_range_squared = sam_range * sam_range;
                let dist_squared = game
                    .map
                    .euclidean_dist_squared(game.unit_any(structure).tile, sam_unit.tile)
                    as f64;
                if dist_squared <= sam_range_squared {
                    score += 10.0;
                    if sam_unit.level > 1 {
                        score += (sam_unit.level as f64 - 1.0) * 7.5;
                    }
                }
            }
            // A small random factor breaks ties.
            score += self.rnd().next_int(0.0, 5.0);
            scored.push((structure, score));
        }

        // Descending by score (stable).
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));

        // 50% of the time, pick the second or third best for variety.
        if scored.len() >= 2 && self.rnd().chance(2.0) {
            let pick_index = if scored.len() >= 3 {
                self.rnd().next_int(1.0, 3.0) as usize
            } else {
                1
            };
            return Some(scored[pick_index].0);
        }

        Some(scored[0].0)
    }
}

impl NationStructureBehavior {
    /// `upgradeSam()`: Hard and Impossible first bring the SAM guarding most up to a hydrogen bomb's blast (PR 6518).
    pub(super) fn upgrade_sam(&mut self, game: &mut GameImpl) -> bool {
        if Self::is_hard_or_impossible(game)
            && let Some(sam) = self.sam_protecting_most(game, SAM_HYDRO_PROOF_LEVEL)
        {
            let room = SAM_HYDRO_PROOF_LEVEL - game.unit_any(sam).level as f64;
            return self.upgrade_structure(game, Some(sam), room);
        }
        let best = self.sam_protecting_most(game, f64::INFINITY);
        self.upgrade_structure(game, best, f64::INFINITY)
    }

    /// `levelRooms(structures)`: per structure the levels it may still get; Hard and Impossible keep big
    /// investments under finished SAMs once an enemy owns a missile silo.
    pub(super) fn level_rooms(&self, game: &GameImpl, structures: &[UnitId]) -> Vec<f64> {
        let max_level = uncovered_max_level(Self::difficulty(game));
        let Some(max_level) =
            max_level.filter(|_| self.uses_sams(game) && self.enemy_owns_missile_silo(game))
        else {
            return vec![f64::INFINITY; structures.len()];
        };
        let sams: Vec<UnitId> = game
            .player(self.player)
            .units_of(UnitType::SAMLauncher)
            .into_iter()
            .filter(|&sam| !game.unit_any(sam).is_under_construction())
            .collect();
        structures
            .iter()
            .map(|&s| {
                let u = game.unit_any(s);
                if !SAM_PROTECTED_TYPES.contains(&u.unit_type)
                    || Self::is_covered_by_sam(game, u.tile, &sams)
                {
                    f64::INFINITY
                } else {
                    f64::max(0.0, max_level - u.level as f64)
                }
            })
            .collect()
    }

    fn uses_sams(&self, game: &GameImpl) -> bool {
        self.uses_structure(
            game,
            UnitType::SAMLauncher,
            self.shared_water_components.is_some(),
        )
    }

    fn enemy_owns_missile_silo(&self, game: &GameImpl) -> bool {
        let me = game.player(self.player);
        game.players().into_iter().any(|p| {
            game.player(p).player_type() != PlayerType::Bot
                && !me.is_friendly(p, false)
                && game.player(p).unit_count(UnitType::MissileSilo) > 0
        })
    }

    /// `buildCoveringSam()`: a SAM over some structures no SAM covers yet, not even one under construction.
    pub(super) fn build_covering_sam(&mut self, game: &mut GameImpl) -> bool {
        if !self.uses_sams(game)
            || self.spendable_gold(game) < self.get_perceived_cost(game, UnitType::SAMLauncher)
        {
            return false;
        }
        let sams = game.player(self.player).units_of(UnitType::SAMLauncher);
        let uncovered: Vec<TileRef> = game
            .player(self.player)
            .units_of_types(&SAM_PROTECTED_TYPES)
            .into_iter()
            .map(|u| game.unit_any(u).tile)
            .filter(|&tile| !Self::is_covered_by_sam(game, tile, &sams))
            .collect();
        if uncovered.is_empty() {
            return false;
        }
        let radius = game.config().sam_range(1.0);
        let Some(tile) = self.sam_tile_near(game, &uncovered, radius) else {
            return false;
        };
        self.log.queue(
            game,
            self.player,
            Decision::Construct {
                unit_type: UnitType::SAMLauncher,
                tile,
            },
        );
        true
    }
}
