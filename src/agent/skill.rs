//! The agent skill ships inside the binary, so nobody needs the repository.

use std::fs;
use std::path::PathBuf;

pub const SKILL: &str = include_str!("../../skill/scant/SKILL.md");

fn default_dir() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .ok_or("HOME is not set")?;
    Ok(PathBuf::from(home).join(".claude").join("skills"))
}

/// Writes DIR/scant/SKILL.md. An empty dir means the default Claude Code skills folder.
pub fn install(dir: &str) -> Result<String, String> {
    let base = if dir.is_empty() {
        default_dir()?
    } else {
        PathBuf::from(dir)
    };
    let target = base.join("scant");
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    let file = target.join("SKILL.md");
    fs::write(&file, SKILL).map_err(|e| e.to_string())?;
    Ok(format!("skill installed at {}", file.display()))
}
