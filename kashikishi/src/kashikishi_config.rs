use serde::{Deserialize, Serialize};
use ui_support::editor_settings::EditorSettings;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct KashikishiConfig {
    pub(crate) font: Option<String>,
    pub(crate) ascii_override_font: Option<String>,
    /// true ならカラー絵文字フォント (Noto Color Emoji) を、false なら白黒の Noto Emoji を使う
    #[serde(default)]
    pub(crate) color_emoji: bool,
    /// 組み込みシェーダーアートの識別名 (例: "starfield_warp", "gradient")
    pub(crate) background_shader: Option<String>,
    #[serde(default)]
    pub(crate) editor_settings: EditorSettings,
}

impl KashikishiConfig {
    pub fn load() -> Self {
        let config_file = Self::config_file();
        if config_file.exists() {
            let config_json = std::fs::read_to_string(config_file).unwrap();
            serde_json::from_str(&config_json).unwrap()
        } else {
            let config = KashikishiConfig::default();
            let config_json = serde_json::to_string(&config).unwrap();
            if let Some(dir) = config_file.parent() {
                std::fs::create_dir_all(dir).unwrap();
            }
            std::fs::write(config_file, config_json).unwrap();
            config
        }
    }

    pub fn save(&self) {
        let config_json = serde_json::to_string_pretty(self).unwrap();
        std::fs::write(Self::config_file(), config_json).unwrap();
    }

    fn config_file() -> std::path::PathBuf {
        crate::paths::config_file()
    }
}
