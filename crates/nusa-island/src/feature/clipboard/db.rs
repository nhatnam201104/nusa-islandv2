//! Lưu trữ lịch sử clipboard bằng SQLite (`WAL`, quyền `0o700`/`0o600`, khử trùng lặp SHA-256).

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use gtk::glib;
use rusqlite::{Connection, params};

const PREVIEW_MAX_CHARS: usize = 160;

/// Một bản ghi lịch sử clipboard lưu trong SQLite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardEntry {
    pub id: i64,
    pub hash: String,
    pub content: String,
    pub preview: String,
    pub pinned: bool,
    pub updated_at_ms: i64,
}

/// Đường dẫn mặc định `$XDG_DATA_HOME/nusa-island/clipboard.db` (khớp `DATA_DIR` khi backup/restore).
pub fn default_db_path() -> PathBuf {
    glib::user_data_dir()
        .join("nusa-island")
        .join("clipboard.db")
}

/// Băm SHA-256 dạng hex chữ thường cho nội dung văn bản.
pub fn content_hash(content: &str) -> String {
    glib::compute_checksum_for_string(glib::ChecksumType::Sha256, content)
        .expect("SHA-256 checksum is always available in GLib")
        .to_string()
}

/// Gom các chuỗi khoảng trắng thành một dấu cách `' '`, cắt hai đầu và giới hạn tối đa 160 ký tự UTF-8.
pub fn make_preview(content: &str) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    for (idx, word) in content.split_whitespace().enumerate() {
        if count >= PREVIEW_MAX_CHARS {
            break;
        }
        if idx > 0 {
            out.push(' ');
            count += 1;
        }
        for ch in word.chars() {
            if count >= PREVIEW_MAX_CHARS {
                break;
            }
            out.push(ch);
            count += 1;
        }
    }
    out
}

/// Kho lưu trữ SQLite cho feature `clipboard`.
pub struct ClipboardDb {
    conn: Connection,
    path: Option<PathBuf>,
}

impl ClipboardDb {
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

    /// Liệt kê toàn bộ bản ghi theo thứ tự: đã ghim trước, mới nhất trước, cùng mốc thời gian thì `id` lớn hơn trước.
    pub fn list_all(&self) -> rusqlite::Result<Vec<ClipboardEntry>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, hash, content, preview, pinned, updated_at_ms
             FROM entries
             ORDER BY pinned DESC, updated_at_ms DESC, id DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let pinned_int: i64 = row.get(4)?;
            Ok(ClipboardEntry {
                id: row.get(0)?,
                hash: row.get(1)?,
                content: row.get(2)?,
                preview: row.get(3)?,
                pinned: pinned_int != 0,
                updated_at_ms: row.get(5)?,
            })
        })?;
        rows.collect()
    }

    /// Ghi nhận một lần copy: upsert theo SHA-256 (giữ nguyên `pinned` nếu trùng), sau đó cắt tỉa mục chưa ghim.
    pub fn record_copy(
        &mut self,
        content: &str,
        now_ms: i64,
        max_unpinned: usize,
    ) -> rusqlite::Result<()> {
        let hash = content_hash(content);
        let preview = make_preview(content);
        let limit = i64::try_from(max_unpinned).unwrap_or(i64::MAX);

        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO entries (hash, content, preview, pinned, updated_at_ms)
             VALUES (?1, ?2, ?3, 0, ?4)
             ON CONFLICT(hash) DO UPDATE SET
                 content = excluded.content,
                 preview = excluded.preview,
                 updated_at_ms = excluded.updated_at_ms",
            params![hash, content, preview, now_ms],
        )?;
        prune_unpinned_tx(&tx, limit)?;
        tx.commit()?;
        let _ = self.enforce_file_modes();
        Ok(())
    }

    /// Đổi trạng thái ghim của bản ghi theo `id` (không tự động cắt tỉa ngay khi bỏ ghim).
    pub fn set_pinned(&mut self, id: i64, pinned: bool) -> rusqlite::Result<()> {
        let val = i64::from(pinned);
        self.conn.execute(
            "UPDATE entries SET pinned = ?1 WHERE id = ?2",
            params![val, id],
        )?;
        let _ = self.enforce_file_modes();
        Ok(())
    }

    /// Xoá một bản ghi theo `id`.
    pub fn delete_entry(&mut self, id: i64) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM entries WHERE id = ?1", params![id])?;
        let _ = self.enforce_file_modes();
        Ok(())
    }

    /// Xoá mọi bản ghi chưa ghim (`pinned = 0`), giữ nguyên các mục đã ghim.
    pub fn clear_unpinned(&mut self) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM entries WHERE pinned = 0", [])?;
        let _ = self.enforce_file_modes();
        Ok(())
    }

    /// Cắt tỉa các mục chưa ghim sao cho chỉ giữ tối đa `max_unpinned` mục mới nhất.
    pub fn prune_unpinned(&mut self, max_unpinned: usize) -> rusqlite::Result<()> {
        let limit = i64::try_from(max_unpinned).unwrap_or(i64::MAX);
        let tx = self.conn.transaction()?;
        prune_unpinned_tx(&tx, limit)?;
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
        "CREATE TABLE IF NOT EXISTS entries (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             hash TEXT NOT NULL UNIQUE,
             content TEXT NOT NULL,
             preview TEXT NOT NULL,
             pinned INTEGER NOT NULL DEFAULT 0,
             updated_at_ms INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_entries_order
             ON entries (pinned DESC, updated_at_ms DESC, id DESC);",
    )
}

fn prune_unpinned_tx(tx: &rusqlite::Transaction<'_>, limit: i64) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM entries
         WHERE pinned = 0
           AND id NOT IN (
               SELECT id FROM entries
               WHERE pinned = 0
               ORDER BY updated_at_ms DESC, id DESC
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
            "nusa-clip-test-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn preview_collapses_whitespace_and_truncates_utf8_to_160_chars() {
        assert_eq!(make_preview("  \t\n  "), "");
        assert_eq!(
            make_preview("  xin\n\t  chào   thế\u{00A0}giới  "),
            "xin chào thế giới"
        );

        let long = "😀á ".repeat(90);
        let preview = make_preview(&long);
        assert_eq!(preview.chars().count(), PREVIEW_MAX_CHARS);
        assert!(preview.is_char_boundary(preview.len()));
    }

    #[test]
    fn dedup_preserves_pinned_and_prunes_only_unpinned() {
        let mut db = ClipboardDb::open_in_memory().unwrap();

        db.record_copy("alpha", 10, 2).unwrap();
        db.record_copy("beta", 20, 2).unwrap();
        db.record_copy("gamma", 30, 2).unwrap();

        let entries = db.list_all().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].content, "gamma");
        assert_eq!(entries[1].content, "beta");

        // Ghim "beta", rồi copy thêm 2 mục mới -> "beta" vẫn còn dù limit = 2.
        let beta_id = entries[1].id;
        db.set_pinned(beta_id, true).unwrap();
        db.record_copy("delta", 40, 2).unwrap();
        db.record_copy("epsilon", 50, 2).unwrap();

        let entries = db.list_all().unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].content, "beta");
        assert!(entries[0].pinned);
        assert_eq!(entries[1].content, "epsilon");
        assert_eq!(entries[2].content, "delta");

        // Copy lại "beta" -> cập nhật updated_at_ms nhưng vẫn giữ pinned = true.
        db.record_copy("beta", 60, 2).unwrap();
        let entries = db.list_all().unwrap();
        assert_eq!(entries[0].id, beta_id);
        assert!(entries[0].pinned);
        assert_eq!(entries[0].updated_at_ms, 60);

        // Bỏ ghim không tự prune ngay.
        db.set_pinned(beta_id, false).unwrap();
        assert_eq!(db.list_all().unwrap().len(), 3);

        // Prune tường minh giữ 2 mục chưa ghim mới nhất ("beta" ở 60, "epsilon" ở 50).
        db.prune_unpinned(2).unwrap();
        let entries = db.list_all().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].content, "beta");
        assert_eq!(entries[1].content, "epsilon");

        // Ghim "epsilon", xoá "beta", rồi clear_unpinned.
        let eps_id = entries[1].id;
        db.set_pinned(eps_id, true).unwrap();
        db.delete_entry(beta_id).unwrap();
        db.record_copy("zeta", 70, 2).unwrap();
        db.clear_unpinned().unwrap();

        let entries = db.list_all().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].content, "epsilon");
    }

    #[test]
    fn open_enforces_dir_0700_file_0600_and_wal_mode() {
        let base = unique_temp_dir("perms");
        let data_dir = base.join("nusa-island");
        fs::create_dir_all(&data_dir).unwrap();
        fs::set_permissions(&data_dir, fs::Permissions::from_mode(0o755)).unwrap();

        let db_path = data_dir.join("clipboard.db");
        let wal_path = sibling_path(&db_path, "-wal");
        let shm_path = sibling_path(&db_path, "-shm");
        // Tạo sẵn file -wal/-shm với quyền rộng để kiểm tra open() siết về 0o600.
        fs::write(&wal_path, b"").unwrap();
        fs::write(&shm_path, b"").unwrap();
        fs::set_permissions(&wal_path, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(&shm_path, fs::Permissions::from_mode(0o644)).unwrap();

        let mut db = ClipboardDb::open(&db_path).unwrap();
        db.record_copy("hello", 1, 10).unwrap();

        let dir_mode = fs::metadata(&data_dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);

        let db_mode = fs::metadata(&db_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(db_mode, 0o600);

        for aux in [&wal_path, &shm_path] {
            if aux.exists() {
                let mode = fs::metadata(aux).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600, "aux file mode mismatch: {}", aux.display());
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
        assert_eq!(p.file_name().and_then(|s| s.to_str()), Some("clipboard.db"));
        assert_eq!(
            p.parent().and_then(|s| s.file_name()).and_then(|s| s.to_str()),
            Some("nusa-island")
        );
    }
}
