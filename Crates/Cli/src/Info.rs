// SPDX-License-Identifier: AGPL-3.0-only
//! `ofsim info`: one JSON line of build and map metadata per record (for tools, CI manifests and triage).

use anyhow::Result;
use ofsim_engine::Builds::Rules::{Rules, RulesError, known_builds};
use ofsim_record::Records::GameRecord;
use serde_json::{Value, json};
use std::path::Path;

/// Metadata of one record: commit, class, port status, map key, turns and recorded hash count.
pub fn info(path: &Path) -> Result<Value> {
    let record = GameRecord::load_decompressed(path)?;
    let commit12 = record.git_commit.get(..12).unwrap_or(&record.git_commit);
    let class = known_builds()
        .find(|(build, _)| *build == commit12)
        .map(|(_, class)| class.to_string());
    let ported = match Rules::for_commit(&record.git_commit) {
        Ok(_) => true,
        Err(RulesError::NotPorted { .. } | RulesError::UnknownBuild { .. }) => false,
    };
    let config = &record.info.config;
    Ok(json!({
        "record": record.info.game_id,
        "commit12": commit12,
        "class": class,
        "ported": ported,
        "map": config.game_map,
        "mapKey": ofsim_map::directory_key_of(&config.game_map).ok(),
        "type": serde_json::to_value(&config.game_type)?,
        "mode": serde_json::to_value(&config.game_mode)?,
        "start": record.info.start,
        "turns": record.turns.len(),
        "hashes": record.turns.iter().filter(|t| t.hash.is_some()).count(),
    }))
}

/// Prints one JSON line per record; unreadable records print an `error` line. Returns the error count.
pub fn print_all(paths: &[std::path::PathBuf]) -> usize {
    let mut errors = 0;
    for path in paths {
        match info(path) {
            Ok(value) => println!("{value}"),
            Err(e) => {
                errors += 1;
                println!(
                    "{}",
                    json!({"path": path.display().to_string(), "error": format!("{e:#}")})
                );
            }
        }
    }
    errors
}
