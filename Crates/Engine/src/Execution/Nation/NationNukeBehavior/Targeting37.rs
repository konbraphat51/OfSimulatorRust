// SPDX-License-Identifier: AGPL-3.0-only
//! Port of src/core/execution/nation/NationNukeBehavior.ts (part: targeting37): target choice of v0.37.0 on (PRs 6518 and 6590).
//! Upstream: OpenFrontIO (© OpenFront and Contributors), translated to Rust.

use super::*;
use crate::Execution::Nation::NationMIRVBehavior::victory_denial_target;
use crate::Execution::Nation::NationUtils::runaway_leader_to_nuke;
use crate::Game::GameImpl::PendingBomb;
use std::collections::HashMap;

/// `IncomingNuke`: a bomb in flight or about to spawn.
pub(super) type IncomingNuke = PendingBomb;

/// In FFA, no nukes on an enemy whose army is under this share of the army of the friend it fights.
fn min_threat_ratio(difficulty: Difficulty) -> f64 {
    match difficulty {
        Difficulty::Easy => 0.0,
        Difficulty::Medium => 0.2,
        Difficulty::Hard => 0.35,
        Difficulty::Impossible => 0.5,
    }
}

/// Teams: atom bombs' worth of nukes flying at a player's land from which we'd rather nuke another enemy.
const TEAM_NUKE_SATURATION: i64 = 3;

/// Teams: players we look for a nuke spot on before giving up for this round.
const MAX_TEAM_NUKE_TARGETS: usize = 3;

/// The budget and bookkeeping of a v0.37 SAM salvo.
pub(super) struct SalvoBudget<'a> {
    /// Every incoming bomb.
    pub incoming: &'a [IncomingNuke],
    /// Gold the salvo may spend.
    pub budget: Gold,
    /// Whether the gold comes from the nuke fund.
    pub from_fund: bool,
}

/// `incomingNukes(game)`: every player's nukes in flight, and those whose bombs don't exist yet.
pub(super) fn incoming_nukes(game: &mut GameImpl) -> Vec<IncomingNuke> {
    let mut nukes = Vec::new();
    for unit in game.units_of_types(&[
        UnitType::AtomBomb,
        UnitType::HydrogenBomb,
        UnitType::MIRV,
        UnitType::MIRVWarhead,
    ]) {
        let u = game.unit_any(unit);
        if let Some(tile) = u.target_tile() {
            nukes.push(PendingBomb {
                owner: u.owner,
                tile,
                unit_type: u.unit_type,
            });
        }
    }
    nukes.extend(game.pending_bombs());
    nukes
}

/// `isNukeAlreadyLandingNear(game, incoming, tile, nukeType)`: MIRVs don't count until they split.
pub(super) fn is_landing_near_incoming(
    game: &GameImpl,
    incoming: &[IncomingNuke],
    tile: TileRef,
    nuke_type: UnitType,
) -> bool {
    let config = game.config();
    let our_inner_radius = config.nuke_magnitudes(nuke_type).inner;
    incoming.iter().any(|nuke| {
        if nuke.unit_type == UnitType::MIRV {
            return false;
        }
        let sum_radius = our_inner_radius + config.nuke_magnitudes(nuke.unit_type).inner;
        game.map.euclidean_dist_squared(tile, nuke.tile) as f64 <= sum_radius * sum_radius
    })
}

/// `circleTiles(game, center, radius)`: map tiles on the circle around center.
fn circle_tiles(game: &GameImpl, center: TileRef, radius: f64) -> Vec<TileRef> {
    let cx = game.x(center) as f64;
    let cy = game.y(center) as f64;
    let mut tiles = Vec::new();
    let mut add = |x: f64, y: f64| {
        if game.is_valid_coord(x as i32, y as i32) {
            tiles.push(game.tile_ref(x as i32, y as i32));
        }
    };
    let mut d = -radius;
    while d <= radius {
        let e = (radius * radius - d * d).sqrt().floor();
        add(cx + d, cy + e);
        add(cx + d, cy - e);
        add(cx + e, cy + d);
        add(cx - e, cy + d);
        d += 1.0;
    }
    tiles
}

/// `sparesLandOf(player, owner)`: our own land and allies' (even AFK ones).
pub(super) fn spares_land_of(game: &GameImpl, player: SmallId, owner: SmallId) -> bool {
    owner == player || game.player(player).is_allied_with(owner)
}

/// `nukeLoad(type)`: atom bombs a nuke counts as; a MIRV alone saturates its target.
fn nuke_load(unit_type: UnitType) -> i64 {
    match unit_type {
        UnitType::HydrogenBomb => 2,
        UnitType::MIRV => TEAM_NUKE_SATURATION,
        _ => 1,
    }
}

/// `incomingNukeLoads`: atom bombs' worth of incoming nukes on each player's land from non-friends.
fn incoming_nuke_loads(game: &GameImpl, incoming: &[IncomingNuke]) -> HashMap<SmallId, i64> {
    let mut loads = HashMap::new();
    for nuke in incoming {
        let owner = game.owner_id(nuke.tile);
        if owner == 0 || game.player(owner).is_friendly(nuke.owner, true) {
            continue;
        }
        *loads.entry(owner).or_insert(0) += nuke_load(nuke.unit_type);
    }
    loads
}

/// `army(player)`: troops at home plus those in its attacks.
fn army(game: &GameImpl, player: SmallId) -> f64 {
    let mut troops = game.player(player).troops();
    for &attack in game.player(player).outgoing_attacks() {
        troops += game.attack(attack).troops();
    }
    troops
}

/// A `yield` of `nukeTargets()`: the visitor returns true to stop the iteration.
type Visit<'a> = dyn FnMut(&GameImpl, SmallId) -> bool + 'a;

impl NationNukeBehavior {
    /// `maybeSendNuke()` of v0.37.0 on (after the silo checks).
    pub(super) fn maybe_send_nuke_v37(&mut self, game: &mut GameImpl, silos: Vec<UnitId>) {
        let saving = self.is_saving_for_mirv(game);
        let incoming = incoming_nukes(game);
        let mut targets = self.nuke_targets_to_try(game, &incoming);
        // The runaway leader, and while saving up for a MIRV a player close to winning, come next.
        let leader = runaway_leader_to_nuke(game, self.player);
        let denial = if saving {
            victory_denial_target(game, self.player)
        } else {
            None
        };
        let exempt: Vec<SmallId> = [leader, denial].into_iter().flatten().collect();
        for &p in &exempt {
            if !targets.contains(&p) {
                targets.push(p);
            }
        }
        if targets.is_empty() {
            return;
        }

        // Only the runaway leader gets the gold set aside for it.
        let gold = game.player(self.player).gold();
        let fund = self
            .nuke_fund
            .as_ref()
            .map_or(0, |f| f.borrow().nuke_fund(game, self.player));
        let others_gold = gold - fund;
        let budget = |target: SmallId| {
            if Some(target) == leader {
                gold
            } else {
                others_gold
            }
        };
        let nuke_types = self.nuke_types_for_budget(game, others_gold);
        let leader_nuke_types = if leader.is_none() {
            Vec::new()
        } else {
            self.nuke_types_for_budget(game, gold)
        };
        if nuke_types.is_empty() && leader_nuke_types.is_empty() {
            return;
        }

        self.remove_old_nuke_events(game);
        let mut salvo_target: Option<SmallId> = None;
        for (i, &target) in targets.iter().enumerate() {
            // Saving up for a MIRV holds nukes back, but not from those two.
            let held = saving && !exempt.contains(&target);
            if !self.may_nuke(game, target, held) {
                // Without either to fall back on, a first pick we may not nuke ends the round.
                if i == 0 && exempt.is_empty() {
                    return;
                }
                continue;
            }
            let types = if Some(target) == leader {
                &leader_nuke_types
            } else {
                &nuke_types
            };
            if types.is_empty() {
                continue;
            }
            if !held && salvo_target.is_none() {
                salvo_target = Some(target);
            }
            if let Some(launched) = self.try_nuke(game, target, types, &silos, &incoming) {
                if Some(target) == leader {
                    self.spend_nuke_fund(self.cost(game, launched));
                }
                return;
            }
        }
        if Self::difficulty(game) == Difficulty::Impossible
            && let Some(target) = salvo_target
        {
            let salvo = SalvoBudget {
                incoming: &incoming,
                budget: budget(target),
                from_fund: Some(target) == leader,
            };
            self.maybe_destroy_enemy_sam(game, target, Some(salvo));
        }
    }

    /// Takes cost out of the nuke fund, if we keep one.
    pub(super) fn spend_nuke_fund(&self, cost: Gold) {
        if let Some(fund) = &self.nuke_fund {
            fund.borrow_mut().spend_nuke_fund(cost);
        }
    }

    fn may_nuke(&mut self, game: &mut GameImpl, target: SmallId, held: bool) -> bool {
        game.player(target).player_type() != PlayerType::Bot
            && !game.player(self.player).is_on_same_team(target)
            && self
                .attack_behavior
                .borrow_mut()
                .should_attack(game, target)
            && (!held || self.is_hitting_us(game, target))
    }

    /// `tryNuke`: launches our best nuke at the best spot on target and returns its type.
    fn try_nuke(
        &mut self,
        game: &mut GameImpl,
        target: SmallId,
        nuke_types: &[UnitType],
        silos: &[UnitId],
        incoming: &[IncomingNuke],
    ) -> Option<UnitType> {
        let strike = self.is_strike(game, target);
        let structures = game.player(target).units_of_types(STRUCTURES);
        let num_random_tiles = if Self::difficulty(game) == Difficulty::Impossible {
            30
        } else {
            10
        };
        let random_tiles =
            rand_territory_tile_array(&mut self.rnd(), game, target, num_random_tiles);
        let mut candidates: Vec<TileRef> = Vec::new();
        let mut seen: HashSet<TileRef> = HashSet::new();
        for t in random_tiles
            .into_iter()
            .chain(structures.iter().map(|&u| game.unit_any(u).tile))
        {
            if seen.insert(t) {
                candidates.push(t);
            }
        }

        for &nuke_type in nuke_types {
            let Some(tile) = self.find_best_nuke_tile_v37(
                game,
                nuke_type,
                target,
                &candidates,
                silos,
                &structures,
                strike,
                incoming,
            ) else {
                continue;
            };
            self.send_nuke(game, tile, nuke_type, target, 0.0);
            if strike && Self::follows_up_strikes(game) {
                self.strikes.push(Strike {
                    target,
                    tile,
                    tick: game.ticks(),
                    nuke: None,
                });
            }
            return Some(nuke_type);
        }
        None
    }

    /// `nukeTypesToTry(budget)`: hydrogen bomb first; on Hard and Impossible, an atom bomb as well.
    fn nuke_types_for_budget(&self, game: &GameImpl, budget: Gold) -> Vec<UnitType> {
        let config = game.config();
        let difficulty = config.game_config().difficulty;
        let mut types: Vec<UnitType> = Vec::new();
        if !config.is_unit_disabled(UnitType::HydrogenBomb)
            && budget >= self.get_perceived_nuke_cost(game, UnitType::HydrogenBomb)
        {
            types.push(UnitType::HydrogenBomb);
        }
        if (types.is_empty()
            || difficulty == Difficulty::Hard
            || difficulty == Difficulty::Impossible)
            && !config.is_unit_disabled(UnitType::AtomBomb)
            && budget >= self.get_perceived_nuke_cost(game, UnitType::AtomBomb)
        {
            types.push(UnitType::AtomBomb);
        }
        types
    }

    #[allow(clippy::too_many_arguments)]
    fn find_best_nuke_tile_v37(
        &self,
        game: &GameImpl,
        nuke_type: UnitType,
        nuke_target: SmallId,
        candidates: &[TileRef],
        silos: &[UnitId],
        structures: &[UnitId],
        strike: bool,
        incoming: &[IncomingNuke],
    ) -> Option<TileRef> {
        let difficulty = Self::difficulty(game);
        let range = game.config().nuke_magnitudes(nuke_type).outer;
        let mut scored: Vec<(TileRef, f64)> = Vec::new();

        'outer: for &tile in candidates {
            // Cheap pre-filter on the blast's rim; blast_hits_friendly checks the whole blast of the winner.
            let mut rim = circle_tiles(game, tile, range);
            rim.extend(circle_tiles(game, tile, (range / 2.0).floor()));
            for t in rim {
                if !self.is_valid_nuke_tile(game, t, nuke_target) {
                    continue 'outer;
                }
            }
            let Some(spawn_tile) = game.player(self.player).can_build(nuke_type, tile, None) else {
                continue;
            };

            let mut coverage = 0.0;
            if difficulty != Difficulty::Easy {
                if is_landing_near_incoming(game, incoming, tile, nuke_type) {
                    continue;
                }
                coverage = self.enemy_land_blast_coverage(game, tile, nuke_type);
                if coverage < min_blast_coverage(nuke_type) {
                    continue;
                }
            }

            if (difficulty == Difficulty::Hard || difficulty == Difficulty::Impossible)
                && self.is_trajectory_interceptable_by_sam(game, spawn_tile, tile, None)
            {
                continue;
            }

            let value = self.nuke_tile_score(game, tile, silos, structures, nuke_type);
            let skip = if difficulty == Difficulty::Impossible && !strike {
                value <= 0.0
            } else {
                value < 0.0
            };
            if skip {
                continue;
            }
            scored.push((tile, value + coverage * FULL_BLAST_COVERAGE_VALUE));
        }
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        let margin = if strike { STRIKE_BORDER_MARGIN } else { 0.0 };
        scored
            .into_iter()
            .find(|&(tile, _)| !self.blast_hits_friendly(game, tile, nuke_type, margin))
            .map(|(tile, _)| tile)
    }

    /// `blastHitsFriendly`: our or an ally's land (widened by margin), or a teammate's structure, finished or not.
    pub(super) fn blast_hits_friendly(
        &self,
        game: &GameImpl,
        center: TileRef,
        nuke_type: UnitType,
        margin: f64,
    ) -> bool {
        let radius = game.config().nuke_magnitudes(nuke_type).outer;
        let me = game.player(self.player);
        if game.any_unit_nearby(
            center,
            radius,
            STRUCTURES,
            |unit| unit.owner != 0 && me.is_on_same_team(unit.owner),
            None,
            true,
        ) {
            return true;
        }
        let spared_ids: HashSet<SmallId> = game
            .players()
            .into_iter()
            .filter(|&p| spares_land_of(game, self.player, p))
            .collect();
        let outer = radius + margin;
        let cx = game.x(center) as f64;
        let cy = game.y(center) as f64;
        let mut dy = -outer;
        while dy <= outer {
            let mut dx = -outer;
            while dx <= outer {
                if dx * dx + dy * dy <= outer * outer
                    && game.is_valid_coord((cx + dx) as i32, (cy + dy) as i32)
                {
                    let owner_id = game.owner_id(game.tile_ref((cx + dx) as i32, (cy + dy) as i32));
                    if spared_ids.contains(&owner_id) {
                        return true;
                    }
                }
                dx += 1.0;
            }
            dy += 1.0;
        }
        false
    }

    /// `isStrike(target)`: whether a nuke on target softens it up for our attack.
    fn is_strike(&self, game: &GameImpl, target: SmallId) -> bool {
        match Self::difficulty(game) {
            Difficulty::Easy => false,
            Difficulty::Medium => self.troops_attacking(game, target) > 0.0,
            Difficulty::Hard | Difficulty::Impossible => self.can_strike(game, target),
        }
    }

    /// `nukeTargetsToTry(incoming)`: in FFA our top pick; in Teams a few picks, heavily bombarded players last.
    fn nuke_targets_to_try(
        &mut self,
        game: &mut GameImpl,
        incoming: &[IncomingNuke],
    ) -> Vec<SmallId> {
        if Self::game_mode(game) != GameMode::Team {
            return self.find_best_nuke_target_v37(game).into_iter().collect();
        }
        let loads = incoming_nuke_loads(game, incoming);
        let player = self.player;
        let mut fresh: Vec<SmallId> = Vec::new();
        let mut bombarded: Vec<SmallId> = Vec::new();
        self.nuke_targets(game, &mut |game, target| {
            if game.player(target).player_type() == PlayerType::Bot
                || game.player(player).is_on_same_team(target)
                || fresh.contains(&target)
                || bombarded.contains(&target)
            {
                return false;
            }
            if loads.get(&target).copied().unwrap_or(0) >= TEAM_NUKE_SATURATION {
                bombarded.push(target);
                false
            } else {
                fresh.push(target);
                fresh.len() == MAX_TEAM_NUKE_TARGETS
            }
        });
        fresh.extend(bombarded);
        fresh.truncate(MAX_TEAM_NUKE_TARGETS);
        fresh
    }

    /// `findBestNukeTarget()` of v0.37.0 on: the first of `nukeTargets()`.
    pub(super) fn find_best_nuke_target_v37(&mut self, game: &mut GameImpl) -> Option<SmallId> {
        let mut first = None;
        self.nuke_targets(game, &mut |_, p| {
            first = Some(p);
            true
        });
        first
    }

    /// `*nukeTargets()`: who we'd nuke, most urgent first, evaluated lazily like the upstream generator.
    fn nuke_targets(&mut self, game: &mut GameImpl, visit: &mut Visit<'_>) {
        let difficulty = Self::difficulty(game);
        let game_mode = Self::game_mode(game);
        // On Hard and Impossible with only 2 players left, target the only other one.
        if (difficulty == Difficulty::Hard || difficulty == Difficulty::Impossible)
            && game.players().len() == 2
            && let Some(other) = game.players().into_iter().find(|&p| p != self.player)
        {
            visit(game, other);
            return;
        }

        // Retaliate against incoming attacks (most important).
        let incoming_attack_player = self
            .attack_behavior
            .borrow_mut()
            .find_incoming_attack_player(game);
        if let Some(p) = incoming_attack_player
            && !self.is_harmless_to(game, p, self.player)
            && visit(game, p)
        {
            return;
        }

        for p in self.incoming_nuke_senders(game) {
            if visit(game, p) {
                return;
            }
        }

        // In Teams, back up teammates in their fights before starting our own.
        for p in self.team_fight_targets(game) {
            if visit(game, p) {
                return;
            }
        }

        // On Impossible, prioritize nuking the crown if they have more than 50% of the map.
        if difficulty == Difficulty::Impossible && game_mode == GameMode::FFA {
            let num_tiles_without_fallout = game.num_land_tiles() - game.num_tiles_with_fallout();
            if num_tiles_without_fallout > 0.0 {
                let crown = Self::sorted_by_tiles(game)[0];
                if crown != self.player
                    && !game.player(self.player).is_friendly(crown, false)
                    && game.player(crown).num_tiles_owned() as f64 / num_tiles_without_fallout
                        > CROWN_NEAR_WIN_SHARE
                    && visit(game, crown)
                {
                    return;
                }
            }
        }

        // Soften up a neighbour about as strong as us before attacking it.
        if let Some(p) = self.find_strike_target(game)
            && visit(game, p)
        {
            return;
        }

        // On Impossible, the richest nation hunts very high structure density targets.
        if difficulty == Difficulty::Impossible
            && self.is_richest_nation(game)
            && self.rnd().chance(2.0)
            && let Some(dense_target) = self.find_high_density_target(game)
            && visit(game, dense_target)
        {
            return;
        }

        // Assist allies: their targets that are a threat to them.
        for ally in game.player(self.player).allies() {
            if game.player(ally).targets().is_empty() {
                continue;
            }
            if game.player(self.player).relation(ally) < Relation::Friendly {
                continue;
            }
            for target in game.player(ally).targets() {
                if target == self.player
                    || game.player(self.player).is_friendly(target, false)
                    || self.is_harmless_to(game, target, ally)
                {
                    continue;
                }
                if visit(game, target) {
                    return;
                }
            }
        }

        // The most hated players; much weaker or harmless ones are ignored.
        let my_max_troops = game.player(self.player).max_troops();
        for (other, relation) in game.player(self.player).all_relations_sorted() {
            if relation != Relation::Hostile
                || game.player(self.player).is_friendly(other, false)
                || my_max_troops >= game.player(other).max_troops() * 2.0
                || self.is_harmless_to(game, other, self.player)
            {
                continue;
            }
            if visit(game, other) {
                return;
            }
        }

        // In FFAs, nuke the crown if they are far enough ahead.
        if let Some(crown_target) = self.find_ffa_crown_target_v37(game)
            && visit(game, crown_target)
        {
            return;
        }

        // In Teams, the strongest team.
        self.strongest_team_targets(game, visit);
    }

    /// `*incomingNukeSenders()`: senders of nukes flying at our land.
    fn incoming_nuke_senders(&self, game: &GameImpl) -> Vec<SmallId> {
        let mut senders = Vec::new();
        for nuke in game.units_of_types(&[UnitType::AtomBomb, UnitType::HydrogenBomb]) {
            let unit = game.unit_any(nuke);
            let sender = unit.owner;
            if game.player(self.player).is_friendly(sender, false)
                || self.is_harmless_to(game, sender, self.player)
            {
                continue;
            }
            if let Some(target_tile) = unit.target_tile()
                && game.owner_id(target_tile) == self.player
            {
                senders.push(sender);
            }
        }
        senders
    }

    /// `teamFightTargets()`: enemies attacking our team, biggest attack first, then the ones our teammates attack.
    fn team_fight_targets(&self, game: &GameImpl) -> Vec<SmallId> {
        if Self::game_mode(game) != GameMode::Team || Self::difficulty(game) == Difficulty::Easy {
            return Vec::new();
        }
        let teammates: Vec<SmallId> = game
            .players()
            .into_iter()
            .filter(|&p| p != self.player && game.player(self.player).is_on_same_team(p))
            .collect();
        let biggest_first = |attacks: Vec<AttackId>| {
            let mut attacks: Vec<AttackId> = attacks
                .into_iter()
                .filter(|&a| game.attack(a).troops() > 0.0)
                .collect();
            attacks.sort_by(|&a, &b| {
                game.attack(b)
                    .troops()
                    .partial_cmp(&game.attack(a).troops())
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            attacks
        };
        let incoming: Vec<AttackId> = std::iter::once(self.player)
            .chain(teammates.iter().copied())
            .flat_map(|p| game.player(p).incoming_attacks())
            .collect();
        let outgoing: Vec<AttackId> = teammates
            .iter()
            .flat_map(|&p| game.player(p).outgoing_attacks().to_vec())
            .collect();
        let mut result: Vec<SmallId> = biggest_first(incoming)
            .into_iter()
            .map(|a| game.attack(a).attacker())
            .collect();
        result.extend(
            biggest_first(outgoing)
                .into_iter()
                .map(|a| game.attack(a).target()),
        );
        result.retain(|&p| {
            p != 0
                && game.player(p).player_type() != PlayerType::Bot
                && !game.player(self.player).is_friendly(p, false)
        });
        result
    }

    /// `isHarmlessTo(enemy, friend)`: FFA, whether enemy's army is too small to be worth a nuke.
    fn is_harmless_to(&self, game: &GameImpl, enemy: SmallId, friend: SmallId) -> bool {
        Self::game_mode(game) != GameMode::Team
            && army(game, enemy) < army(game, friend) * min_threat_ratio(Self::difficulty(game))
    }

    /// `findFFACrownTarget()` of v0.37.0 on.
    fn find_ffa_crown_target_v37(&self, game: &GameImpl) -> Option<SmallId> {
        if Self::game_mode(game) != GameMode::FFA || game.players().len() <= 1 {
            return None;
        }
        let first_place = Self::sorted_by_tiles(game)[0];
        if first_place == self.player || game.player(self.player).is_friendly(first_place, false) {
            return None;
        }
        let num_tiles_without_fallout = game.num_land_tiles() - game.num_tiles_with_fallout();
        if num_tiles_without_fallout <= 0.0 {
            return None;
        }
        let first_place_share =
            game.player(first_place).num_tiles_owned() as f64 / num_tiles_without_fallout;
        if first_place_share > CROWN_NEAR_WIN_SHARE {
            return Some(first_place);
        }
        // Below that, only a runaway leader that is far enough ahead of us.
        (runaway_leader_to_nuke(game, self.player) == Some(first_place)).then_some(first_place)
    }

    /// `*strongestTeamTargets()`: players of the strongest other team, our pick first, then the most built-up.
    fn strongest_team_targets(&mut self, game: &mut GameImpl, visit: &mut Visit<'_>) {
        if Self::game_mode(game) != GameMode::Team || game.players().len() <= 1 {
            return;
        }
        let mut team_tiles: OrderedMap<String, f64> = OrderedMap::new();
        let mut team_players: OrderedMap<String, Vec<SmallId>> = OrderedMap::new();
        for p in game.players() {
            // Tribes form a team of their own, often the biggest early on.
            if game.player(p).player_type() == PlayerType::Bot {
                continue;
            }
            let Some(team) = game.player(p).team().cloned() else {
                continue;
            };
            let tiles = team_tiles.get(&team).copied().unwrap_or(0.0);
            team_tiles.insert(
                team.clone(),
                tiles + game.player(p).num_tiles_owned() as f64,
            );
            if let Some(players) = team_players.get_mut(&team) {
                players.push(p);
            } else {
                team_players.insert(team, vec![p]);
            }
        }
        let mut sorted_teams: Vec<(String, f64)> =
            team_tiles.iter().map(|(k, v)| (k.clone(), *v)).collect();
        sorted_teams.sort_by(|a, b| b.1.total_cmp(&a.1));
        if sorted_teams.is_empty() {
            return;
        }
        let mut strongest_team = sorted_teams[0].0.clone();
        if game.player(self.player).team() == Some(&strongest_team) {
            if sorted_teams.len() > 1 {
                strongest_team = sorted_teams[1].0.clone();
            } else {
                return;
            }
        }
        let valid_targets: Vec<SmallId> = team_players
            .get(&strongest_team)
            .unwrap()
            .iter()
            .copied()
            .filter(|&p| !game.player(self.player).is_friendly(p, false))
            .collect();
        if valid_targets.is_empty() {
            return;
        }

        let mut by_levels: Vec<(SmallId, f64)> = valid_targets
            .iter()
            .map(|&p| (p, Self::structure_levels(game, p)))
            .collect();
        by_levels.sort_by(|a, b| b.1.total_cmp(&a.1));
        // Hard and Impossible: one of the three players with the most structure levels.
        let most_structures: Vec<(SmallId, f64)> = by_levels
            .iter()
            .copied()
            .filter(|&(_, levels)| levels > 0.0)
            .take(3)
            .collect();
        let difficulty = Self::difficulty(game);
        let pick = if (difficulty == Difficulty::Hard || difficulty == Difficulty::Impossible)
            && !most_structures.is_empty()
        {
            self.rnd().rand_element(&most_structures).0
        } else if self.rnd().chance(2.0) {
            // Strongest player (the later one wins ties, as upstream's reduce does).
            let mut best = valid_targets[0];
            for &current in &valid_targets[1..] {
                if game.player(best).max_troops() <= game.player(current).max_troops() {
                    best = current;
                }
            }
            best
        } else {
            *self.rnd().rand_element(&valid_targets)
        };
        if visit(game, pick) {
            return;
        }
        for (p, _) in by_levels {
            if visit(game, p) {
                return;
            }
        }
    }
}
