use std::fs;
use std::path::{Path, PathBuf};

const LUA_MAIN: &str = include_str!("../lua/main.lua");
const LUA_DMM_HOOKS: &str = include_str!("../lua/dmm_hooks.lua");
const LUA_VENDOR_SETTINGS_API: &str = include_str!("../lua/vendor/settings_api.lua");
const LUA_VENDOR_MENU_CONTRIB: &str = include_str!("../lua/vendor/menu_contributions.lua");
const LUA_VENDOR_SAFE_FILE: &str = include_str!("../lua/vendor/safe_file.lua");
const MOD_JSON: &str = include_str!("../mod/mod.json");
const DEFAULT_CONFIG_INI: &str = include_str!("../mod/config.ini");

const GAME_FOLDER_NAME: &str = "The Blood of Dawnwalker";

fn steam_library_paths_from_vdf(vdf_path: &Path) -> Vec<PathBuf> {
    let Ok(content) = fs::read_to_string(vdf_path) else {
        return Vec::new();
    };
    let mut libs = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("\"path\"") {
            let val = rest.trim().trim_matches('"').replace("\\\\", "\\");
            if !val.is_empty() {
                libs.push(PathBuf::from(val));
            }
        }
    }
    libs
}

pub fn auto_detect_game_dir() -> Option<String> {
    if let Ok(env_dir) = std::env::var("TBOD_GAME_DIR") {
        let p = PathBuf::from(&env_dir);
        if p.exists() {
            return Some(p.display().to_string());
        }
    }

    let home = std::env::var("HOME").unwrap_or_default();
    let steam_roots = [
        PathBuf::from(&home).join(".local/share/Steam"),
        PathBuf::from(&home).join(".steam/steam"),
        PathBuf::from(&home).join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    ];

    let mut candidates = Vec::new();
    for root in &steam_roots {
        candidates.push(root.join("steamapps/common").join(GAME_FOLDER_NAME));
        for lib in steam_library_paths_from_vdf(&root.join("steamapps/libraryfolders.vdf")) {
            candidates.push(lib.join("steamapps/common").join(GAME_FOLDER_NAME));
        }
    }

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

    let mod_root = mods_dir.join("TbodDsConfigurer");
    let mod_scripts_dir = mod_root.join("Scripts");
    let mod_vendor_dir = mod_scripts_dir.join("vendor");
    fs::create_dir_all(&mod_vendor_dir)
        .map_err(|e| format!("Failed to create {}: {e}", mod_vendor_dir.display()))?;

    let files: [(&PathBuf, &str); 6] = [
        (&mod_root.join("mod.json"), MOD_JSON),
        (&mod_scripts_dir.join("main.lua"), LUA_MAIN),
        (&mod_scripts_dir.join("dmm_hooks.lua"), LUA_DMM_HOOKS),
        (&mod_vendor_dir.join("settings_api.lua"), LUA_VENDOR_SETTINGS_API),
        (&mod_vendor_dir.join("menu_contributions.lua"), LUA_VENDOR_MENU_CONTRIB),
        (&mod_vendor_dir.join("safe_file.lua"), LUA_VENDOR_SAFE_FILE),
    ];
    for (path, contents) in files {
        fs::write(path, contents)
            .map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    }

    let config_ini_path = mod_root.join("config.ini");
    if !config_ini_path.exists() {
        fs::write(&config_ini_path, DEFAULT_CONFIG_INI)
            .map_err(|e| format!("Failed to write {}: {e}", config_ini_path.display()))?;
    }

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

    let mut msg = format!("Installed TbodDsConfigurer to {}", mod_root.display());
    if disabled_legacy {
        msg.push_str(" (disabled DawnwalkerR1SquareSwap in mods.txt)");
    }
    Ok(msg)
}
