use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, Weak},
};

use font_collector::FontData;
use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};

use crate::{
    char_width_calcurator::CharWidth,
    color_glyph::GlyphLayer,
    font_converter::GlyphVertex,
    vector_vertex::{VectorVertex, Vertex},
};

const GLYPH_TABLE: TableDefinition<u32, &[u8]> = TableDefinition::new("glyphs_v3");
// 変換アルゴリズムやバイナリ形式を変更した場合も更新する。
const CACHE_VERSION: u32 = 3;

/// 固定キーのハッシュを使う。Rust の更新で実装が変わった場合はキャッシュも再生成される。
fn fonts_hash(fonts: &[FontData], ascii_override: Option<&FontData>) -> u64 {
    let mut hash = DefaultHasher::new();
    CACHE_VERSION.hash(&mut hash);
    crate::debug_mode::DEBUG_FLAGS
        .show_glyph_outline
        .hash(&mut hash);
    ascii_override.is_some().hash(&mut hash);
    fonts.len().hash(&mut hash);
    for font in ascii_override.into_iter().chain(fonts) {
        font.index.hash(&mut hash);
        font.font_name.hash(&mut hash);
        font.binary.hash(&mut hash);
    }
    hash.finish()
}

fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("kashikishi")
}

fn cache_db_path(fonts: &[FontData], ascii_override: Option<&FontData>) -> PathBuf {
    let hash = fonts_hash(fonts, ascii_override);
    cache_dir().join(format!("glyph_cache_{hash:016x}.redb"))
}

/// グリフキャッシュ（`glyph_cache_*.redb`）をすべて削除する。
/// フォントの組み合わせごとに別ファイルが存在するため、全ファイルを対象とする。
pub fn clear_glyph_cache() {
    let dir = cache_dir();
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            log::info!(
                "グリフキャッシュディレクトリが存在しません: {}",
                dir.display()
            );
            return;
        }
        Err(e) => {
            log::warn!("グリフキャッシュディレクトリの読み込みに失敗: {e}");
            return;
        }
    };

    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let is_cache_file = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("glyph_cache_") && name.ends_with(".redb"));
        if is_cache_file {
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    log::info!("グリフキャッシュを削除しました: {}", path.display());
                    removed += 1;
                }
                Err(e) => log::warn!("グリフキャッシュの削除に失敗 ({}): {e}", path.display()),
            }
        }
    }
    log::info!("グリフキャッシュを {removed} 件削除しました");
}

pub(crate) struct GlyphCache {
    db: Arc<Database>,
}

static OPEN_DATABASES: OnceLock<Mutex<HashMap<PathBuf, Weak<Database>>>> = OnceLock::new();

#[derive(Debug, thiserror::Error)]
enum CacheError {
    #[error(transparent)]
    Transaction(#[from] redb::TransactionError),
    #[error(transparent)]
    Table(#[from] redb::TableError),
    #[error(transparent)]
    Storage(#[from] redb::StorageError),
    #[error(transparent)]
    Commit(#[from] redb::CommitError),
}

impl GlyphCache {
    /// キャッシュを開く。失敗した場合は None を返しログに警告を出す。
    pub(crate) fn open(fonts: &[FontData], ascii_override: Option<&FontData>) -> Option<Self> {
        Self::open_path(&cache_db_path(fonts, ascii_override))
    }

    pub(crate) fn open_path(path: &Path) -> Option<Self> {
        let mut databases = OPEN_DATABASES
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(db) = databases.get(path).and_then(Weak::upgrade) {
            return Some(Self { db });
        }
        if let Some(parent) = path.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            log::warn!("グリフキャッシュディレクトリの作成に失敗: {e}");
            return None;
        }
        match Database::create(path) {
            Ok(db) => {
                log::info!("グリフキャッシュを開きました: {}", path.display());
                let db = Arc::new(db);
                databases.retain(|_, db| db.strong_count() > 0);
                databases.insert(path.to_path_buf(), Arc::downgrade(&db));
                Some(Self { db })
            }
            Err(e) => {
                log::warn!("グリフキャッシュのオープンに失敗: {e}");
                None
            }
        }
    }

    pub(crate) fn get_many(&self, chars: &[(char, CharWidth)]) -> Vec<Option<GlyphVertex>> {
        match self.get_many_inner(chars) {
            Ok(glyphs) => glyphs,
            Err(e) => {
                log::warn!("グリフキャッシュの読み込みに失敗: {e}");
                chars.iter().map(|_| None).collect()
            }
        }
    }

    fn get_many_inner(
        &self,
        chars: &[(char, CharWidth)],
    ) -> Result<Vec<Option<GlyphVertex>>, CacheError> {
        let read_txn = self.db.begin_read()?;
        let table = match read_txn.open_table(GLYPH_TABLE) {
            Ok(table) => table,
            Err(redb::TableError::TableDoesNotExist(_)) => {
                return Ok(chars.iter().map(|_| None).collect());
            }
            Err(e) => return Err(e.into()),
        };
        chars
            .iter()
            .map(|&(c, _)| {
                let Some(entry) = table.get(c as u32)? else {
                    return Ok(None);
                };
                let glyph = deserialize_glyph_vertex(entry.value()).filter(|glyph| glyph.c == c);
                if glyph.is_none() {
                    log::warn!("グリフキャッシュが不正なため再生成します: {c:?}");
                }
                Ok(glyph)
            })
            .collect()
    }

    pub(crate) fn set_many<'a>(&self, glyphs: impl Iterator<Item = &'a GlyphVertex>) {
        let mut glyphs = glyphs.peekable();
        if glyphs.peek().is_none() {
            return;
        }
        if let Err(e) = self.set_many_inner(glyphs) {
            log::warn!("グリフキャッシュへの書き込みに失敗: {e}");
        }
    }

    fn set_many_inner<'a>(
        &self,
        glyphs: impl Iterator<Item = &'a GlyphVertex>,
    ) -> Result<(), CacheError> {
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(GLYPH_TABLE)?;
            for glyph in glyphs {
                let data = serialize_glyph_vertex(glyph);
                table.insert(glyph.c as u32, data.as_slice())?;
            }
        }
        write_txn.commit()?;
        Ok(())
    }
}

// ---- シリアライズ / デシリアライズ ----

fn serialize_vector_vertex(v: &VectorVertex, buf: &mut Vec<u8>) {
    // Vertex は bytemuck::Pod なのでそのままバイト列に変換できる
    let vertex_bytes: &[u8] = bytemuck::cast_slice(&v.vertex);
    buf.extend_from_slice(&(v.vertex.len() as u32).to_le_bytes());
    buf.extend_from_slice(vertex_bytes);
    buf.extend_from_slice(&(v.index.len() as u32).to_le_bytes());
    for &i in &v.index {
        buf.extend_from_slice(&i.to_le_bytes());
    }
}

fn deserialize_vector_vertex(data: &[u8], pos: &mut usize) -> Option<VectorVertex> {
    let vertex_len = u32::from_le_bytes(data.get(*pos..*pos + 4)?.try_into().ok()?) as usize;
    *pos += 4;
    // bytemuck::cast_slice はアライメントを要求するため、フィールドを個別に読み出す
    data.get(*pos..(*pos).checked_add(vertex_len.checked_mul(12)?)?)?;
    let mut vertex = Vec::with_capacity(vertex_len);
    for _ in 0..vertex_len {
        let x = f32::from_le_bytes(data.get(*pos..*pos + 4)?.try_into().ok()?);
        *pos += 4;
        let y = f32::from_le_bytes(data.get(*pos..*pos + 4)?.try_into().ok()?);
        *pos += 4;
        let vertex_type = u32::from_le_bytes(data.get(*pos..*pos + 4)?.try_into().ok()?);
        *pos += 4;
        vertex.push(Vertex {
            position: [x, y],
            vertex_type,
        });
    }

    let index_len = u32::from_le_bytes(data.get(*pos..*pos + 4)?.try_into().ok()?) as usize;
    *pos += 4;
    data.get(*pos..(*pos).checked_add(index_len.checked_mul(4)?)?)?;
    let mut index = Vec::with_capacity(index_len);
    for _ in 0..index_len {
        index.push(u32::from_le_bytes(
            data.get(*pos..*pos + 4)?.try_into().ok()?,
        ));
        *pos += 4;
    }
    if index
        .iter()
        .any(|&i| i < 2 || (i - 2) as usize >= vertex_len)
        || vertex
            .iter()
            .any(|v| !v.position.iter().all(|p| p.is_finite()))
    {
        return None;
    }
    Some(VectorVertex { vertex, index })
}

fn serialize_layers(layers: &[GlyphLayer], buf: &mut Vec<u8>) {
    buf.extend_from_slice(&(layers.len() as u32).to_le_bytes());
    for layer in layers {
        match layer.color {
            Some(color) => {
                buf.push(1);
                for value in color {
                    buf.extend_from_slice(&value.to_le_bytes());
                }
            }
            None => buf.push(0),
        }
        serialize_vector_vertex(&layer.vertex, buf);
    }
}

fn deserialize_layers(data: &[u8], pos: &mut usize) -> Option<Vec<GlyphLayer>> {
    let len = u32::from_le_bytes(data.get(*pos..*pos + 4)?.try_into().ok()?) as usize;
    *pos += 4;
    // 1 レイヤーは最低でも色の有無と 2 つの長さで 9 バイトある。巨大な長さで確保しないよう確認する。
    if len == 0 || len.checked_mul(9)? > data.len() - *pos {
        return None;
    }
    let mut layers = Vec::with_capacity(len);
    for _ in 0..len {
        let flag = *data.get(*pos)?;
        *pos += 1;
        let color = match flag {
            1 => {
                let mut color = [0.0; 4];
                for value in &mut color {
                    *value = f32::from_le_bytes(data.get(*pos..*pos + 4)?.try_into().ok()?);
                    *pos += 4;
                }
                if !color.iter().all(|value| value.is_finite()) {
                    return None;
                }
                Some(color)
            }
            0 => None,
            _ => return None,
        };
        let vertex = deserialize_vector_vertex(data, pos)?;
        layers.push(GlyphLayer { vertex, color });
    }
    Some(layers)
}

fn serialize_glyph_vertex(g: &GlyphVertex) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&(g.c as u32).to_le_bytes());
    serialize_layers(&g.h_layers, &mut buf);
    match &g.v_layers {
        Some(v) => {
            buf.push(1);
            serialize_layers(v, &mut buf);
        }
        None => buf.push(0),
    }
    buf
}

fn deserialize_glyph_vertex(data: &[u8]) -> Option<GlyphVertex> {
    let mut pos = 0;
    let c = char::from_u32(u32::from_le_bytes(data.get(pos..pos + 4)?.try_into().ok()?))?;
    pos += 4;
    let h_layers = deserialize_layers(data, &mut pos)?;
    let flag = *data.get(pos)?;
    pos += 1;
    let v_layers = match flag {
        1 => Some(deserialize_layers(data, &mut pos)?),
        0 => None,
        _ => return None,
    };
    if pos != data.len() {
        return None;
    }
    Some(GlyphVertex {
        c,
        h_layers,
        v_layers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VectorVertexBuilder;

    #[test]
    fn cache_identity_includes_face_order_and_ascii_role() {
        let a = FontData {
            font_name: "a".into(),
            binary: vec![1, 2],
            index: 0,
        };
        let b = FontData {
            font_name: "b".into(),
            binary: vec![3],
            index: 0,
        };
        let original = fonts_hash(&[a.clone(), b.clone()], None);
        assert_eq!(original, fonts_hash(&[a.clone(), b.clone()], None));
        assert_ne!(original, fonts_hash(&[b.clone(), a.clone()], None));
        assert_ne!(original, fonts_hash(std::slice::from_ref(&b), Some(&a)));
        let mut changed = a.clone();
        changed.index = 1;
        assert_ne!(
            fonts_hash(std::slice::from_ref(&a), None),
            fonts_hash(&[changed], None)
        );
        let mut changed = a.clone();
        changed.font_name = "Noto a".into();
        assert_ne!(
            fonts_hash(std::slice::from_ref(&a), None),
            fonts_hash(&[changed], None)
        );
        let mut changed = a.clone();
        changed.binary.push(0);
        assert_ne!(fonts_hash(&[a], None), fonts_hash(&[changed], None));
    }

    #[test]
    fn malformed_glyph_is_a_cache_miss() {
        let dir = tempfile::tempdir().unwrap();
        let cache = GlyphCache::open_path(&dir.path().join("glyph.redb")).unwrap();
        let txn = cache.db.begin_write().unwrap();
        {
            let mut table = txn.open_table(GLYPH_TABLE).unwrap();
            table.insert('A' as u32, &[0xff; 8][..]).unwrap();
        }
        txn.commit().unwrap();
        assert!(
            cache
                .get_many(&[('A', CharWidth::Regular)])
                .pop()
                .unwrap()
                .is_none()
        );
        // 巨大な長さでメモリを確保しないことも確認する。
        let mut invalid_length = ('A' as u32).to_le_bytes().to_vec();
        invalid_length.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(deserialize_glyph_vertex(&invalid_length).is_none());
    }

    #[test]
    fn simultaneous_converters_share_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("glyph.redb");
        let first = GlyphCache::open_path(&path).unwrap();
        let second = GlyphCache::open_path(&path).unwrap();
        assert!(Arc::ptr_eq(&first.db, &second.db));
        let glyph = GlyphVertex {
            c: 'A',
            h_layers: vec![GlyphLayer {
                vertex: VectorVertex {
                    vertex: vec![],
                    index: vec![],
                },
                color: None,
            }],
            v_layers: None,
        };
        first.set_many(std::iter::once(&glyph));
        assert!(
            second
                .get_many(&[('A', CharWidth::Regular)])
                .pop()
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn cached_legacy_geometry_preserves_windfoil_curves() {
        let build = || {
            let mut builder = VectorVertexBuilder::new();
            builder.move_to(0.0, 0.0);
            builder.line_to(2.0, 0.0);
            builder.quad_to(3.0, 2.0, 0.0, 2.0);
            builder.close();
            builder.build()
        };
        let glyph = GlyphVertex {
            c: 'A',
            h_layers: vec![
                GlyphLayer {
                    vertex: build(),
                    color: None,
                },
                GlyphLayer {
                    vertex: build(),
                    color: Some([0.5, 0.25, 1.0, 0.75]),
                },
            ],
            v_layers: Some(vec![GlyphLayer {
                vertex: build(),
                color: None,
            }]),
        };
        let restored = deserialize_glyph_vertex(&serialize_glyph_vertex(&glyph)).unwrap();
        assert_eq!(restored.c, glyph.c);
        assert_eq!(restored.h_layers.len(), 2);
        for (restored, original) in restored.h_layers.iter().zip(&glyph.h_layers) {
            assert_eq!(restored.vertex.curves(), original.vertex.curves());
            assert_eq!(restored.vertex.index, original.vertex.index);
            assert_eq!(restored.color, original.color);
        }
        assert_eq!(
            restored.v_layers.unwrap()[0].vertex.curves(),
            glyph.v_layers.unwrap()[0].vertex.curves()
        );
    }
}
