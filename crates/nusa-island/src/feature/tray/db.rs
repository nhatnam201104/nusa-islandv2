//! Lưu trữ danh sách tệp trong khay bằng SQLite (`WAL`, quyền `0o700`/`0o600`).
//! Không bao giờ sao chép hay đọc nội dung tệp gốc; chỉ lưu URI, tên hiển thị và MIME.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use gtk::gio::prelude::FileExt;
use gtk::{gio, glib};
use rusqlite::{Connection, params};

use super::protocol::{MAX_URI_BYTES, MAX_URIS_PER_MESSAGE, is_valid_file_uri};

pub const DISPLAY_NAME_MAX_CHARS: usize = 128;

/// Một mục tệp được ghim trong khay kéo-thả.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItem {
    pub id: i64,
    pub uri: String,
    pub display_name: String,
    pub mime_type: String,
    pub added_at_ms: i64,
}

impl TrayItem {
    /// Giải mã URI thành đường dẫn cục bộ nếu là `file://` hợp lệ.
    pub fn local_path(&self) -> Option<PathBuf> {
        decode_local_uri(&self.uri)
    }
}

/// Dữ liệu đã kiểm chứng của một URI hợp lệ tồn tại trên đĩa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedFile {
    pub uri: String,
    pub display_name: String,
    pub mime_type: String,
}

/// Đường dẫn mặc định `$XDG_DATA_HOME/nusa-island/tray.db`.
pub fn default_db_path() -> PathBuf {
    glib::user_data_dir().join("nusa-island").join("tray.db")
}

/// Giải mã URI `file://` thành đường dẫn cục bộ (không kiểm tra tồn tại trên đĩa).
pub fn decode_local_uri(raw_uri: &str) -> Option<PathBuf> {
    if !is_valid_file_uri(raw_uri) {
        return None;
    }
    let Ok((path, host)) = glib::filename_from_uri(raw_uri) else {
        return None;
    };
    if host
        .as_deref()
        .is_some_and(|h| !h.is_empty() && !h.eq_ignore_ascii_case("localhost"))
    {
        return None;
    }
    Some(path)
}

/// Giải mã URI `file://`, kiểm tra tệp tồn tại trên đĩa, đoán MIME (không đọc nội dung tệp)
/// và tạo tên hiển thị an toàn.
pub fn resolve_local_file(raw_uri: &str) -> Option<ResolvedFile> {
    let path = decode_local_uri(raw_uri)?;
    if !path.try_exists().unwrap_or(false) {
        return None;
    }
    let canonical_uri = gio::File::for_path(&path).uri().to_string();
    if !is_valid_file_uri(&canonical_uri) {
        return None;
    }
    let mime_type = guess_mime_type(&path);
    let display_name = safe_display_name(&path);
    Some(ResolvedFile {
        uri: canonical_uri,
        display_name,
        mime_type,
    })
}

/// Đoán MIME bằng `gio::content_type_guess(Some(path), None)`, không đọc nội dung tệp.
pub fn guess_mime_type(path: &Path) -> String {
    let (ctype, uncertain) = gio::content_type_guess(Some(path), None);
    if uncertain && path.is_dir() {
        "inode/directory".to_owned()
    } else {
        ctype.to_string()
    }
}

/// Trích tên tệp an toàn (loại ký tự điều khiển, cắt tối đa `DISPLAY_NAME_MAX_CHARS` ký tự UTF-8).
pub fn safe_display_name(path: &Path) -> String {
    let raw = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(DISPLAY_NAME_MAX_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "Tệp".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// Tách danh sách `text/uri-list` hoặc nhiều dòng URI `file://...` nhận từ `DropTarget`.
pub fn parse_uri_list(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.len() > MAX_URI_BYTES || !line.starts_with("file://") {
            continue;
        }
        if seen.insert(line.to_owned()) {
            out.push(line.to_owned());
            if out.len() >= MAX_URIS_PER_MESSAGE {
                break;
            }
        }
    }
    out
}

/// Kho lưu trữ SQLite cho feature `tray`.
pub struct TrayDb {
    conn: Connection,
    path: Option<PathBuf>,
}

impl TrayDb {
    /// Mở hoặc tạo DB tại `path`, ép quyền thư mục `0o700`, bật `WAL` và ép quyền file `0o600`.
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            ensure_dir_0700(parent).map_err(io_to_sqlite_err)?;
        }

        let conn = Connection::open(path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;\n\
             PRAGMA synchronous = NORMAL;",
        )?;
        init_schema(&conn)?;

        let db = Self {
            conn,
            path: Some(path.to_path_buf()),
        };
        db.enforce_file_modes().map_err(io_to_sqlite_err)?;
        Ok(db)
    }

    /// Mở DB trong bộ nhớ (`:memory:`) cho kiểm thử đơn vị.
    #[cfg(test)]
    pub fn open_in_memory() -> rusqlite::Result<Self> {
        let conn = Connection::open_in_memory()?;
        init_schema(&conn)?;
        Ok(Self { conn, path: None })
    }

    /// Liệt kê toàn bộ mục trong khay theo thứ tự mới nhất trước.
    pub fn list_all(&self) -> rusqlite::Result<Vec<TrayItem>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, uri, display_name, mime_type, added_at_ms
             FROM tray_items
             ORDER BY added_at_ms DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(TrayItem {
                id: row.get(0)?,
                uri: row.get(1)?,
                display_name: row.get(2)?,
                mime_type: row.get(3)?,
                added_at_ms: row.get(4)?,
            })
        })?;
        rows.collect()
    }

    /// Upsert theo `uri` và cắt tỉa giữ tối đa `max_items` mục mới nhất.
    pub fn upsert_items(
        &mut self,
        items: &[ResolvedFile],
        now_ms: i64,
        max_items: usize,
    ) -> rusqlite::Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let limit = i64::try_from(max_items).unwrap_or(i64::MAX);
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO tray_items (uri, display_name, mime_type, added_at_ms)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(uri) DO UPDATE SET
                     display_name = excluded.display_name,
                     mime_type = excluded.mime_type,
                     added_at_ms = excluded.added_at_ms",
            )?;
            for (idx, item) in items.iter().enumerate() {
                let ts = now_ms.saturating_add(i64::try_from(idx).unwrap_or(0));
                stmt.execute(params![item.uri, item.display_name, item.mime_type, ts])?;
            }
        }
        prune_tx(&tx, limit)?;
        tx.commit()?;
        let _ = self.enforce_file_modes();
        Ok(())
    }

    /// Xoá một mục theo `id`.
    pub fn delete_item(&mut self, id: i64) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM tray_items WHERE id = ?1", params![id])?;
        let _ = self.enforce_file_modes();
        Ok(())
    }

    /// Xoá các mục không hợp lệ / không còn trên đĩa theo danh sách `id`.
    pub fn delete_ids(&mut self, ids: &[i64]) -> rusqlite::Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare("DELETE FROM tray_items WHERE id = ?1")?;
            for &id in ids {
                stmt.execute(params![id])?;
            }
        }
        tx.commit()?;
        let _ = self.enforce_file_modes();
        Ok(())
    }

    /// Xoá toàn bộ mục trong khay.
    pub fn clear(&mut self) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM tray_items", [])?;
        let _ = self.enforce_file_modes();
        Ok(())
    }

    /// Cắt tỉa giữ tối đa `max_items` mục mới nhất.
    pub fn prune(&mut self, max_items: usize) -> rusqlite::Result<()> {
        let limit = i64::try_from(max_items).unwrap_or(i64::MAX);
        let tx = self.conn.transaction()?;
        prune_tx(&tx, limit)?;
        tx.commit()?;
        let _ = self.enforce_file_modes();
        Ok(())
    }

    fn enforce_file_modes(&self) -> io::Result<()> {
        let Some(ref path) = self.path else {
            return Ok(());
        };
        set_mode_0600_if_exists(path)?;
        set_mode_0600_if_exists(&sibling_path(path, "-wal"))?;
        set_mode_0600_if_exists(&sibling_path(path, "-shm"))?;
        Ok(())
    }
}

fn init_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS tray_items (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             uri TEXT NOT NULL UNIQUE,
             display_name TEXT NOT NULL,
             mime_type TEXT NOT NULL,
             added_at_ms INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_tray_items_order
             ON tray_items (added_at_ms DESC, id DESC);",
    )
}

fn prune_tx(tx: &rusqlite::Transaction<'_>, limit: i64) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM tray_items
         WHERE id NOT IN (
             SELECT id FROM tray_items
             ORDER BY added_at_ms DESC, id DESC
             LIMIT ?1
         )",
        params![limit],
    )?;
    Ok(())
}

fn ensure_dir_0700(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
}

fn set_mode_0600_if_exists(path: &Path) -> io::Result<()> {
    match fs::metadata(path) {
        Ok(_) => fs::set_permissions(path, fs::Permissions::from_mode(0o600)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

fn sibling_path(path: &Path, suffix: &str) -> PathBuf {
    let mut os = OsString::from(path.as_os_str());
    os.push(suffix);
    PathBuf::from(os)
}

fn io_to_sqlite_err(err: io::Error) -> rusqlite::Error {
    rusqlite::Error::InvalidPath(PathBuf::from(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "nusa-tray-test-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn rf(uri: &str, name: &str, mime: &str) -> ResolvedFile {
        ResolvedFile {
            uri: uri.to_owned(),
            display_name: name.to_owned(),
            mime_type: mime.to_owned(),
        }
    }

    #[test]
    fn upsert_deduplicates_prunes_deletes_and_clears() {
        let mut db = TrayDb::open_in_memory().unwrap();

        db.upsert_items(&[], 10, 2).unwrap();
        assert!(db.list_all().unwrap().is_empty());

        db.upsert_items(
            &[
                rf("file:///tmp/a.txt", "a.txt", "text/plain"),
                rf("file:///tmp/b.png", "b.png", "image/png"),
                rf("file:///tmp/c.pdf", "c.pdf", "application/pdf"),
            ],
            100,
            2,
        )
        .unwrap();

        // Giữ 2 mục mới nhất: c.pdf (102) và b.png (101).
        let rows = db.list_all().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].display_name, "c.pdf");
        assert_eq!(rows[1].display_name, "b.png");

        // Upsert lại b.png -> cập nhật thời gian đẩy lên đầu, giữ nguyên số lượng.
        let b_id = rows[1].id;
        db.upsert_items(&[rf("file:///tmp/b.png", "b.png", "image/png")], 200, 2)
            .unwrap();
        let rows = db.list_all().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, b_id);
        assert_eq!(rows[0].added_at_ms, 200);

        // Prune xuống 1 giữ lại b.png.
        db.prune(1).unwrap();
        let rows = db.list_all().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, b_id);

        // Thêm lại và test delete_item, delete_ids, clear.
        db.upsert_items(
            &[
                rf("file:///tmp/d.txt", "d.txt", "text/plain"),
                rf("file:///tmp/e.txt", "e.txt", "text/plain"),
            ],
            300,
            10,
        )
        .unwrap();
        let rows = db.list_all().unwrap();
        assert_eq!(rows.len(), 3);
        db.delete_item(b_id).unwrap();
        assert_eq!(db.list_all().unwrap().len(), 2);

        let ids: Vec<i64> = db.list_all().unwrap().into_iter().take(1).map(|r| r.id).collect();
        db.delete_ids(&[]).unwrap();
        db.delete_ids(&ids).unwrap();
        assert_eq!(db.list_all().unwrap().len(), 1);

        db.clear().unwrap();
        assert!(db.list_all().unwrap().is_empty());
    }

    #[test]
    fn resolves_real_files_ignores_missing_and_truncates_names() {
        let base = unique_temp_dir("resolve");
        fs::create_dir_all(&base).unwrap();

        let txt_path = base.join("báo cáo tháng.txt");
        fs::write(&txt_path, b"do not copy me").unwrap();
        let txt_uri = gio::File::for_path(&txt_path).uri().to_string();

        let resolved = resolve_local_file(&txt_uri).expect("tệp thật phải giải mã được");
        assert_eq!(resolved.display_name, "báo cáo tháng.txt");
        assert!(resolved.mime_type.contains("text"), "{}", resolved.mime_type);
        assert_eq!(
            TrayItem {
                id: 1,
                uri: resolved.uri.clone(),
                display_name: resolved.display_name.clone(),
                mime_type: resolved.mime_type.clone(),
                added_at_ms: 1,
            }
            .local_path(),
            Some(txt_path.clone())
        );

        let sub_dir = base.join("folder");
        fs::create_dir_all(&sub_dir).unwrap();
        let dir_uri = gio::File::for_path(&sub_dir).uri().to_string();
        let dir_resolved = resolve_local_file(&dir_uri).unwrap();
        assert_eq!(dir_resolved.display_name, "folder");
        assert_eq!(dir_resolved.mime_type, "inode/directory");

        // URI không tồn tại, non-file, remote host, hoặc hỏng đều bị bỏ qua.
        let missing_uri = format!("{txt_uri}-missing");
        assert!(resolve_local_file(&missing_uri).is_none());
        assert!(resolve_local_file("https://example.com/a.txt").is_none());
        assert!(resolve_local_file("file://other-host/tmp/a.txt").is_none());
        assert!(resolve_local_file("file://%ZZ").is_none());

        // Cắt an toàn tên UTF-8 dài và loại control chars.
        let long_name = format!("\n{}\t", "ệ".repeat(DISPLAY_NAME_MAX_CHARS + 20));
        let safe = safe_display_name(Path::new(&long_name));
        assert_eq!(safe.chars().count(), DISPLAY_NAME_MAX_CHARS);
        assert!(safe.is_char_boundary(safe.len()));
        assert_eq!(safe_display_name(Path::new("/\n\t")), "Tệp");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn parse_uri_list_filters_comments_duplicates_and_non_file_lines() {
        let mut lines = vec![
            "# comment",
            "",
            "  file:///tmp/one.txt  ",
            "https://example.com/skip.png",
            "file:///tmp/one.txt",
            "/tmp/not-uri.txt",
            "file:///tmp/two%20file.png",
        ];
        let extra: Vec<String> = (0..70).map(|i| format!("file:///tmp/extra-{i}.dat")).collect();
        for s in &extra {
            lines.push(s.as_str());
        }
        let parsed = parse_uri_list(&lines.join("\r\n"));
        assert_eq!(parsed.len(), MAX_URIS_PER_MESSAGE);
        assert_eq!(parsed[0], "file:///tmp/one.txt");
        assert_eq!(parsed[1], "file:///tmp/two%20file.png");
    }

    #[test]
    fn open_enforces_dir_0700_file_0600_and_wal_mode() {
        let base = unique_temp_dir("perms");
        let data_dir = base.join("nusa-island");
        fs::create_dir_all(&data_dir).unwrap();
        fs::set_permissions(&data_dir, fs::Permissions::from_mode(0o755)).unwrap();

        let db_path = data_dir.join("tray.db");
        let wal_path = sibling_path(&db_path, "-wal");
        let shm_path = sibling_path(&db_path, "-shm");
        fs::write(&wal_path, b"").unwrap();
        fs::write(&shm_path, b"").unwrap();
        fs::set_permissions(&wal_path, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(&shm_path, fs::Permissions::from_mode(0o644)).unwrap();

        let mut db = TrayDb::open(&db_path).unwrap();
        db.upsert_items(&[rf("file:///tmp/hello.txt", "hello.txt", "text/plain")], 1, 50)
            .unwrap();

        let dir_mode = fs::metadata(&data_dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);

        let db_mode = fs::metadata(&db_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(db_mode, 0o600);

        for aux in [&wal_path, &shm_path] {
            if aux.exists() {
                let mode = fs::metadata(aux).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600, "aux mode mismatch: {}", aux.display());
            }
        }

        let journal_mode: String = db
            .conn
            .query_row("PRAGMA journal_mode;", [], |row| row.get(0))
            .unwrap();
        assert_eq!(journal_mode.to_ascii_lowercase(), "wal");

        drop(db);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn default_db_path_uses_nusa_island_dir() {
        let p = default_db_path();
        assert_eq!(p.file_name().and_then(|s| s.to_str()), Some("tray.db"));
        assert_eq!(
            p.parent().and_then(|s| s.file_name()).and_then(|s| s.to_str()),
            Some("nusa-island")
        );
    }
}
