use crate::{ColorFormat, Rgba8, Tonemap};
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub save_directory: PathBuf,
    pub win_shift_s_override: bool,
    pub print_screen: bool,
    pub auto_copy: bool,
    pub auto_save: bool,
    pub instant_capture: bool,
    pub launch_at_startup: bool,
    pub default_color_format: ColorFormat,
    pub capture_cursor: bool,
    pub hdr_tonemap: Tonemap,
    pub recording_fps: u32,
    pub recording_audio_loopback: bool,
    pub recent_colors: Vec<Rgba8>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            save_directory: PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default())
                .join("Pictures")
                .join("Screenshots"),
            win_shift_s_override: true,
            print_screen: false,
            auto_copy: true,
            auto_save: true,
            instant_capture: true,
            launch_at_startup: false,
            default_color_format: ColorFormat::Hex,
            capture_cursor: false,
            hdr_tonemap: Tonemap::Aces,
            recording_fps: 60,
            recording_audio_loopback: true,
            recent_colors: vec![],
        }
    }
}
impl Config {
    pub fn path() -> PathBuf {
        PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join("Glint/config.toml")
    }
    pub fn load(path: &Path) -> io::Result<Self> {
        let mut cfg: Self = toml::from_str(&fs::read_to_string(path)?).map_err(io::Error::other)?;
        cfg.recording_fps = cfg.recording_fps.clamp(1, 240);
        Ok(cfg)
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?
        }
        let tmp = path.with_extension("toml.tmp");
        fs::write(
            &tmp,
            toml::to_string_pretty(self).map_err(io::Error::other)?,
        )?;
        fs::rename(tmp, path)
    }
}
