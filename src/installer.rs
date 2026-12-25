use std::fs;
use std::path::{Path, PathBuf};

const LUA_MAIN: &str = include_str!("../lua/main.lua");

pub fn auto_detect_game_dir() -> Option<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let candidates = [
        PathBuf::from("/mnt/nvme-games/SteamLibrary/steamapps/common/The Blood of Dawnwalker"),
        PathBuf::from(home).join(".local/share/Steam/steamapps/common/The Blood of Dawnwalker"),
    ];
    candidates
        .into_iter()
        .find(|p| p.exists())
        .map(|p| p.display().to_string())
}

pub fn install_or_update_mod(game_dir: &str) -> Result<String, String> {
    let game_path = Path::new(game_dir);
    if !game_path.exists() {
        return Err(format!("Game directory does not exist: {game_dir}"));
    }

    let mods_dir = game_path
        .join("Dawnwalker")
        .join("Binaries")
        .join("Win64")
        .join("ue4ss")
        .join("Mods");

    let mod_scripts_dir = mods_dir.join("TbodDsConfigurer").join("Scripts");
    fs::create_dir_all(&mod_scripts_dir)
        .map_err(|e| format!("Failed to create {}: {e}", mod_scripts_dir.display()))?;

    let main_lua_path = mod_scripts_dir.join("main.lua");
    fs::write(&main_lua_path, LUA_MAIN)
        .map_err(|e| format!("Failed to write {}: {e}", main_lua_path.display()))?;

    let mods_txt_path = mods_dir.join("mods.txt");
    let existing = fs::read_to_string(&mods_txt_path).unwrap_or_default();

    let mut lines: Vec<String> = Vec::new();
    let mut found_tbod = false;
    let mut disabled_legacy = false;

    for line in existing.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("TbodDsConfigurer") {
            lines.push("TbodDsConfigurer : 1".to_string());
            found_tbod = true;
        } else if trimmed.starts_with("DawnwalkerR1SquareSwap") {
            lines.push("DawnwalkerR1SquareSwap : 0".to_string());
            disabled_legacy = true;
        } else {
            lines.push(line.to_string());
        }
    }

    if !found_tbod {
        lines.push("TbodDsConfigurer : 1".to_string());
    }

    let mut new_content = lines.join("\n");
    if !new_content.ends_with('\n') {
        new_content.push('\n');
    }
    fs::write(&mods_txt_path, new_content)
        .map_err(|e| format!("Failed to update {}: {e}", mods_txt_path.display()))?;

    let mut msg = format!("Installed TbodDsConfigurer to {}", main_lua_path.display());
    if disabled_legacy {
        msg.push_str(" (disabled DawnwalkerR1SquareSwap in mods.txt)");
    }
    Ok(msg)
}
