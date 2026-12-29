pub mod convert_text;
mod name_cache;

use std::collections::HashSet;
use std::env::consts::OS;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use convert_text::PreferredLanguage;
use log::{info, warn};
use name_cache::{FileStamp, FontNameCache};

#[derive(Debug, Clone)]
pub struct FontData {
    pub font_name: String,
    pub binary: Vec<u8>,
    pub index: u32,
}

/// 絵文字の描画に使うフォントの種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EmojiStyle {
    /// 白黒の絵文字フォント (Noto Emoji など)
    #[default]
    Monochrome,
    /// カラー絵文字フォント (Noto Color Emoji の COLR 版など)
    Color,
}

#[derive(Default)]
pub struct FontRepository {
    font_collector: FontCollector,
    primary_font: Option<FontData>,
    ascii_override_font: Option<FontData>,
    fallback_fonts: Vec<FontData>,
    monochrome_emoji_font: Option<FontData>,
    color_emoji_font: Option<FontData>,
    emoji_style: EmojiStyle,
}

impl FontRepository {
    pub fn new(font_collector: FontCollector) -> Self {
        Self {
            font_collector,
            ..Default::default()
        }
    }

    // 効率的ではないが所有権を頑張ると大変なので一旦ここはあきらめる
    pub fn get_fonts(&self) -> Vec<FontData> {
        let mut fonts = Vec::new();
        if let Some(font) = self.primary_font.as_ref() {
            fonts.push(font.clone());
        }
        for fallback_font in &self.fallback_fonts {
            fonts.push(fallback_font.clone());
        }
        if let Some(font) = self.emoji_font() {
            fonts.push(font.clone());
        }
        fonts
    }

    /// 選択中の絵文字フォント。選択した種類のフォントが無ければもう一方を使う。
    fn emoji_font(&self) -> Option<&FontData> {
        let (selected, other) = match self.emoji_style {
            EmojiStyle::Monochrome => (&self.monochrome_emoji_font, &self.color_emoji_font),
            EmojiStyle::Color => (&self.color_emoji_font, &self.monochrome_emoji_font),
        };
        selected.as_ref().or(other.as_ref())
    }

    /// 絵文字フォントを登録する。絵文字フォントは他の全フォールバックフォントの後に使われる。
    pub fn set_emoji_font_from_binary(&mut self, style: EmojiStyle, data: Vec<u8>) {
        let font_data = self.font_collector.convert_font(data, None);
        match style {
            EmojiStyle::Monochrome => self.monochrome_emoji_font = font_data,
            EmojiStyle::Color => self.color_emoji_font = font_data,
        }
    }

    pub fn set_emoji_style(&mut self, style: EmojiStyle) {
        self.emoji_style = style;
    }

    pub fn emoji_style(&self) -> EmojiStyle {
        self.emoji_style
    }

    pub fn set_primary_font(&mut self, font_name: &str) {
        if let Some(font_data) = self.font_collector.load_font(font_name) {
            self.primary_font = Some(font_data);
        }
    }

    pub fn clear_primary_font(&mut self) {
        self.primary_font = None;
    }

    pub fn set_ascii_override_font(&mut self, font_name: &str) {
        if let Some(font_data) = self.font_collector.load_font(font_name) {
            self.ascii_override_font = Some(font_data);
        }
    }

    pub fn clear_ascii_override_font(&mut self) {
        self.ascii_override_font = None;
    }

    pub fn get_ascii_override_font(&self) -> Option<FontData> {
        self.ascii_override_font.clone()
    }

    pub fn add_fallback_font_from_system(&mut self, font_name: &str) {
        if let Some(font_data) = self.font_collector.load_font(font_name) {
            self.fallback_fonts.push(font_data);
        }
    }

    pub fn add_fallback_font_from_binary(&mut self, data: Vec<u8>, font_name: Option<String>) {
        if let Some(font_data) = self.font_collector.convert_font(data, font_name) {
            self.fallback_fonts.push(font_data);
        }
    }

    pub fn list_font_names(&self) -> Vec<String> {
        self.font_collector.list_font_names()
    }

    // get_fonts と同じ優先順でフォント名だけを返す(バイナリを複製しない)
    pub fn font_names(&self) -> Vec<&str> {
        self.primary_font
            .iter()
            .chain(self.fallback_fonts.iter())
            .chain(self.emoji_font())
            .map(|font| font.font_name.as_str())
            .collect()
    }

    pub fn ascii_override_font_name(&self) -> Option<&str> {
        self.ascii_override_font
            .as_ref()
            .map(|font| font.font_name.as_str())
    }
}

pub struct FontCollector {
    font_paths: Vec<PathBuf>,
    preffered_language: Option<PreferredLanguage>,
    name_cache: Mutex<FontNameCache>,
    catalog: Mutex<Option<FontCatalog>>,
}

struct FontCatalog {
    files: Vec<(PathBuf, Option<FileStamp>)>,
    fonts: Arc<Vec<Font>>,
}

impl Default for FontCollector {
    fn default() -> Self {
        Self {
            font_paths: Vec::new(),
            preffered_language: Some(PreferredLanguage::Japanese),
            name_cache: Mutex::new(FontNameCache::default()),
            catalog: Mutex::new(None),
        }
    }
}

impl FontCollector {
    /// フォント名の解析結果をキャッシュするファイルを設定する。
    /// 設定しない場合でもプロセス内ではキャッシュされる。
    pub fn set_name_cache_file(&mut self, path: PathBuf) {
        *self.catalog.get_mut().unwrap_or_else(|e| e.into_inner()) = None;
        self.name_cache
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .set_file_path(path);
    }

    pub fn add_system_fonts(&mut self) {
        self.font_paths.push(system_font_dir());
        if let Some(path) = user_font_dir() {
            self.font_paths.push(path)
        }
    }

    pub fn add_font_path(&mut self, path: PathBuf) {
        self.font_paths.push(path);
    }

    fn list_font_files(&self) -> Vec<(PathBuf, Option<FileStamp>)> {
        let mut fonts = Vec::new();

        for font_path in &self.font_paths {
            let Ok(metadata) = std::fs::metadata(font_path) else {
                warn!("font_path:{:?} not found", font_path);
                continue;
            };
            if metadata.is_file() {
                fonts.push((font_path.clone(), FileStamp::from_metadata(&metadata)));
                continue;
            }
            for entry in std::fs::read_dir(font_path).unwrap() {
                let entry = entry.unwrap();
                // Windows では DirEntry::metadata が追加のファイルアクセスなしで取得できるので速い
                let metadata = match entry.metadata() {
                    Ok(metadata) if metadata.is_symlink() => std::fs::metadata(entry.path()),
                    other => other,
                };
                if let Ok(metadata) = metadata
                    && metadata.is_file()
                {
                    fonts.push((entry.path(), FileStamp::from_metadata(&metadata)));
                }
            }
        }
        fonts
    }

    fn list_fonts(&self) -> Arc<Vec<Font>> {
        let started = web_time::Instant::now();
        let font_files = self.list_font_files();
        let mut catalog = self.catalog.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(catalog) = catalog.as_ref()
            && catalog.files == font_files
            && font_files.iter().all(|(_, stamp)| stamp.is_some())
        {
            return catalog.fonts.clone();
        }
        let mut cache = self.name_cache.lock().unwrap_or_else(|e| e.into_inner());
        cache.ensure_loaded(self.preffered_language);

        let mut fonts = Vec::new();
        let mut found_paths = HashSet::new();
        let mut hits = 0;
        for (font_path, stamp) in &font_files {
            let stamp = *stamp;
            let cached_names = stamp.and_then(|stamp| cache.get(font_path, stamp).cloned());
            let font_names = match (cached_names, stamp) {
                (Some(names), _) => {
                    hits += 1;
                    names
                }
                (None, Some(stamp)) => {
                    let names = font_names(font_path, self.preffered_language);
                    cache.insert(font_path.clone(), stamp, names.clone());
                    names
                }
                (None, None) => font_names(font_path, self.preffered_language),
            };
            found_paths.insert(font_path.clone());
            if font_names.is_empty() {
                continue;
            }
            log::debug!("font_path:{:?}, names:{:?}", font_path, font_names);
            fonts.push(Font::File(font_path.clone(), font_names));
        }
        cache.retain(&found_paths);
        cache.save_if_dirty(self.preffered_language);
        info!(
            "フォント一覧: {} files, {hits} cache hits, {:?}",
            font_files.len(),
            started.elapsed()
        );
        let fonts = Arc::new(fonts);
        *catalog = Some(FontCatalog {
            files: font_files,
            fonts: fonts.clone(),
        });
        fonts
    }

    pub fn list_font_names(&self) -> Vec<String> {
        let mut font_names = self
            .list_fonts()
            .iter()
            .flat_map(|font| match font {
                Font::File(_path, names) => names.iter().cloned(),
                Font::InMemory(_id, names) => names.iter().cloned(),
            })
            .collect::<Vec<String>>();
        font_names.sort();
        font_names
    }

    pub fn load_font(&self, font_name: &str) -> Option<FontData> {
        self.list_fonts()
            .iter()
            .map(|f| (f, f.font_index(font_name)))
            .filter(|(_, idx)| idx.is_some())
            .map(|(f, idx)| FontData {
                font_name: String::from(font_name),
                binary: f.data(),
                index: idx.unwrap(),
            })
            .next()
    }

    pub fn convert_font(&self, data: Vec<u8>, font_name: Option<String>) -> Option<FontData> {
        let ref_font = font_name.as_ref();
        let names = font_names_from_data(&data, self.preffered_language);
        names
            .into_iter()
            .enumerate()
            .find(|(_idx, name)| ref_font.is_none_or(|f_name| f_name == name))
            .map(|(idx, name)| FontData {
                font_name: name,
                binary: data,
                index: idx as u32,
            })
    }
}

fn system_font_dir() -> PathBuf {
    match OS {
        "windows" => PathBuf::from("C:\\Windows\\Fonts"),
        "macos" => PathBuf::from("/System/Library/Fonts"),
        // FIXME: Linuxの場合はフォントがサブディレクトリに分かれていることがあるのでこのままではよろしくない
        "linux" => PathBuf::from("/usr/share/fonts"),
        _ => PathBuf::new(),
    }
}

fn user_font_dir() -> Option<PathBuf> {
    if let Some(font_dir) = dirs::font_dir() {
        return Some(font_dir);
    }
    if let Some(user_dir) = dirs::home_dir() {
        return Some(user_dir.join("AppData/Local/Microsoft/Windows/Fonts"));
    }
    None
}

fn font_names(font_path: &Path, preferred_language: Option<PreferredLanguage>) -> Vec<String> {
    match std::fs::read(font_path) {
        Ok(data) => font_names_from_data(data.as_slice(), preferred_language),
        Err(e) => {
            warn!("failed to read font file:{:?}, error:{}", font_path, e);
            Vec::new()
        }
    }
}

fn font_names_from_data(data: &[u8], preferred_language: Option<PreferredLanguage>) -> Vec<String> {
    let mut font_names = Vec::new();
    let names = convert_text::font_name(data, preferred_language);
    for name in names {
        font_names.push(name);
    }
    info!("font_name_length:{}", font_names.len());
    font_names
}

#[derive(Debug, Clone)]
pub enum Font {
    File(PathBuf, Vec<String>),
    InMemory(u16, Vec<String>),
}

impl Font {
    fn names(&self) -> Vec<String> {
        match self {
            Font::File(_path, names) => names.clone(),
            Font::InMemory(_id, names) => names.clone(),
        }
    }

    fn font_index(&self, font_name: &str) -> Option<u32> {
        self.names()
            .iter()
            .position(|name| name == font_name)
            .map(|idx| idx as u32)
    }

    fn data(&self) -> Vec<u8> {
        match self {
            Font::File(path, _names) => std::fs::read(path).unwrap(),
            Font::InMemory(_id, _names) => todo!(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "windows", target_os = "macos"))]
    #[test]
    fn test_list_font_names() {
        let mut collector = FontCollector::default();
        collector.add_system_fonts();
        let font_names = collector.list_font_names();
        assert!(!font_names.is_empty(), "Font names should not be empty");
        for name in font_names {
            println!("font_name: {}", name);
        }
    }

    #[test]
    fn test_add_custom_font_path() {
        let mut collector = FontCollector::default();
        collector.add_font_path(PathBuf::from("../fonts"));
        let font_names = collector.list_font_names();
        assert_eq!(
            font_names.len(),
            3,
            "There should be 3 fonts in the custom path"
        );
    }

    #[test]
    fn test_no_fonts_found() {
        let collector = FontCollector::default();
        let font_names = collector.list_font_names();
        assert!(
            font_names.is_empty(),
            "Font names should be empty when no fonts are found"
        );
    }

    #[test]
    fn emoji_font_follows_style_after_fallbacks() {
        let mut repository = FontRepository::new(FontCollector::default());
        repository.add_fallback_font_from_binary(
            std::fs::read("../fonts/BIZUDMincho-Regular.ttf").unwrap(),
            None,
        );
        repository.set_emoji_font_from_binary(
            EmojiStyle::Monochrome,
            std::fs::read("../fonts/NotoEmoji-Regular.ttf").unwrap(),
        );
        let monochrome = repository.font_names().last().unwrap().to_string();
        // カラー絵文字フォントが無ければ白黒のものを使う
        repository.set_emoji_style(EmojiStyle::Color);
        assert_eq!(repository.font_names().last().unwrap(), &monochrome);

        repository.set_emoji_font_from_binary(
            EmojiStyle::Color,
            std::fs::read("../fonts/NotoColorEmoji-COLRv1.ttf").unwrap(),
        );
        let names = repository.font_names();
        assert_eq!(names.len(), 2);
        assert_ne!(names[1], monochrome);
        assert_eq!(repository.get_fonts().len(), 2);

        repository.set_emoji_style(EmojiStyle::Monochrome);
        assert_eq!(repository.font_names()[1], monochrome);
    }

    #[test]
    fn test_missing_font_directories() {
        let mut collector = FontCollector::default();
        // Add a non-existent path
        collector.add_font_path(PathBuf::from("../non_existent_fonts"));
        let font_names = collector.list_font_names();
        assert!(
            font_names.is_empty(),
            "Font names should be empty when font directories are missing"
        );
    }

    #[test]
    fn test_name_cache_file_is_reused_and_invalidated() {
        let dir = tempfile::tempdir().unwrap();
        let font_path = dir.path().join("font.ttf");
        std::fs::copy("../fonts/BIZUDMincho-Regular.ttf", &font_path).unwrap();
        let cache_path = dir.path().join("cache").join("font_names.json");
        let new_collector = || {
            let mut collector = FontCollector::default();
            collector.add_font_path(font_path.clone());
            collector.set_name_cache_file(cache_path.clone());
            collector
        };

        let original_names = new_collector().list_font_names();
        assert_eq!(original_names.len(), 1);
        assert!(cache_path.exists(), "cache file should be written");

        // ファイルが変わっていなければフォントを解析せずキャッシュの値を使う
        let cache_text = std::fs::read_to_string(&cache_path).unwrap();
        let tampered = cache_text.replace(&original_names[0], "Cached Font Name");
        std::fs::write(&cache_path, tampered).unwrap();
        assert_eq!(
            new_collector().list_font_names(),
            vec!["Cached Font Name".to_string()]
        );

        // フォントファイルが変わったら解析し直す
        std::fs::copy("../fonts/NotoEmoji-Regular.ttf", &font_path).unwrap();
        let updated_names = new_collector().list_font_names();
        assert_eq!(updated_names.len(), 1);
        assert_ne!(updated_names, vec!["Cached Font Name".to_string()]);
        assert_ne!(updated_names, original_names);
    }

    #[test]
    fn catalog_is_reused_and_tracks_font_changes() {
        let dir = tempfile::tempdir().unwrap();
        let font_path = dir.path().join("font.ttf");
        std::fs::copy("../fonts/BIZUDMincho-Regular.ttf", &font_path).unwrap();
        let mut collector = FontCollector::default();
        collector.add_font_path(dir.path().to_path_buf());
        let first = collector.list_fonts();
        assert!(Arc::ptr_eq(&first, &collector.list_fonts()));
        std::fs::copy("../fonts/NotoEmoji-Regular.ttf", &font_path).unwrap();
        let changed = collector.list_fonts();
        assert!(!Arc::ptr_eq(&first, &changed));
        assert_ne!(first[0].names(), changed[0].names());
        let added_path = dir.path().join("added.ttf");
        std::fs::copy("../fonts/BIZUDMincho-Regular.ttf", &added_path).unwrap();
        assert_eq!(collector.list_font_names().len(), 2);
        std::fs::remove_file(font_path).unwrap();
        assert_eq!(collector.list_font_names().len(), 1);
    }

    #[test]
    #[ignore = "システムフォント一覧の cold/warm 計測用"]
    fn font_list_cache_timings() {
        let dir = tempfile::tempdir().unwrap();
        let cache_path = dir.path().join("font_names.json");
        let new_collector = || {
            let mut collector = FontCollector::default();
            collector.add_system_fonts();
            collector.set_name_cache_file(cache_path.clone());
            collector
        };
        let cold = new_collector();
        let started = std::time::Instant::now();
        let expected = cold.list_font_names();
        let cold_time = started.elapsed();
        let warm = new_collector();
        let started = std::time::Instant::now();
        assert_eq!(warm.list_font_names(), expected);
        let warm_time = started.elapsed();
        let started = std::time::Instant::now();
        assert_eq!(warm.list_font_names(), expected);
        println!(
            "{} names: cold={cold_time:?}, disk={warm_time:?}, memory={:?}",
            expected.len(),
            started.elapsed()
        );
    }
}
