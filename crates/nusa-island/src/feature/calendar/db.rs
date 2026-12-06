//! Lưu trữ sự kiện lịch cục bộ bằng SQLite (`WAL`, quyền `0o700` thư mục, `0o600` file/`-wal`/`-shm`).

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use gtk::glib;
use rusqlite::{Connection, params};

use super::protocol::MAX_EVENT_TITLE_CHARS;

/// Một sự kiện lịch cục bộ lưu trong bảng `local_events`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalEvent {
    pub id: i64,
    pub title: String,
    pub start_ts: i64,
    pub end_ts: i64,
    pub all_day: bool,
    pub created_at_ms: i64,
}

/// Đường dẫn mặc định `$XDG_DATA_HOME/nusa-island/calendar.db`.
pub fn default_db_path() -> PathBuf {
    glib::user_data_dir()
        .join("nusa-island")
        .join("calendar.db")
}

/// Kho lưu trữ SQLite cho các sự kiện lịch cục bộ của feature `calendar`.
pub struct CalendarDb {
    conn: Connection,
    path: Option<PathBuf>,
}

impl CalendarDb {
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

    /// Liệt kê toàn bộ sự kiện cục bộ theo thứ tự `start_ts ASC, end_ts ASC, id ASC`.
    pub fn list_all(&self) -> rusqlite::Result<Vec<LocalEvent>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, start_ts, end_ts, all_day, created_at_ms
             FROM local_events
             ORDER BY start_ts ASC, end_ts ASC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let all_day_int: i64 = row.get(4)?;
            Ok(LocalEvent {
                id: row.get(0)?,
                title: row.get(1)?,
                start_ts: row.get(2)?,
                end_ts: row.get(3)?,
                all_day: all_day_int != 0,
                created_at_ms: row.get(5)?,
            })
        })?;
        rows.collect()
    }

    /// Thêm một sự kiện cục bộ vào `local_events`.
    pub fn insert_event(
        &mut self,
        title: &str,
        start_ts: i64,
        end_ts: i64,
        all_day: bool,
        created_at_ms: i64,
    ) -> rusqlite::Result<LocalEvent> {
        let trimmed = title.trim();
        if trimmed.is_empty()
            || trimmed.chars().count() > MAX_EVENT_TITLE_CHARS
            || end_ts < start_ts
        {
            return Err(rusqlite::Error::InvalidParameterName(
                "invalid calendar event fields".to_owned(),
            ));
        }

        self.conn.execute(
            "INSERT INTO local_events (title, start_ts, end_ts, all_day, created_at_ms)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![trimmed, start_ts, end_ts, i64::from(all_day), created_at_ms],
        )?;
        let id = self.conn.last_insert_rowid();
        let _ = self.enforce_file_modes();
        Ok(LocalEvent {
            id,
            title: trimmed.to_owned(),
            start_ts,
            end_ts,
            all_day,
            created_at_ms,
        })
    }

    /// Xoá một sự kiện cục bộ theo `id`.
    pub fn delete_event(&mut self, id: i64) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM local_events WHERE id = ?1", params![id])?;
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
        "CREATE TABLE IF NOT EXISTS local_events (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             title TEXT NOT NULL,
             start_ts INTEGER NOT NULL,
             end_ts INTEGER NOT NULL,
             all_day INTEGER NOT NULL DEFAULT 0,
             created_at_ms INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS idx_local_events_start
             ON local_events (start_ts ASC, end_ts ASC, id ASC);",
    )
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
            "nusa-cal-db-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn crud_orders_by_start_ts_and_validates_inputs() {
        let mut db = CalendarDb::open_in_memory().unwrap();
        assert!(db.list_all().unwrap().is_empty());

        let later = db
            .insert_event("  Họp chiều  ", 2000, 3000, false, 10)
            .unwrap();
        let earlier = db
            .insert_event("Cả ngày", 1000, 1000, true, 20)
            .unwrap();
        assert_eq!(later.title, "Họp chiều");
        assert!(earlier.id != later.id);

        let rows = db.list_all().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "Cả ngày");
        assert!(rows[0].all_day);
        assert_eq!(rows[1].title, "Họp chiều");
        assert!(!rows[1].all_day);

        // Từ chối tiêu đề rỗng, quá dài, hoặc end_ts < start_ts.
        assert!(db.insert_event("   ", 10, 20, false, 1).is_err());
        assert!(db.insert_event(&"a".repeat(201), 10, 20, false, 1).is_err());
        assert!(db.insert_event("Invalid range", 200, 100, false, 1).is_err());

        db.delete_event(earlier.id).unwrap();
        let rows = db.list_all().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, later.id);

        // Xoá id không tồn tại không gây lỗi.
        db.delete_event(999_999).unwrap();
    }

    #[test]
    fn open_enforces_dir_0700_file_0600_and_wal_mode() {
        let base = unique_temp_dir("perms");
        let data_dir = base.join("nusa-island");
        fs::create_dir_all(&data_dir).unwrap();
        fs::set_permissions(&data_dir, fs::Permissions::from_mode(0o755)).unwrap();

        let db_path = data_dir.join("calendar.db");
        let wal_path = sibling_path(&db_path, "-wal");
        let shm_path = sibling_path(&db_path, "-shm");
        fs::write(&wal_path, b"").unwrap();
        fs::write(&shm_path, b"").unwrap();
        fs::set_permissions(&wal_path, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(&shm_path, fs::Permissions::from_mode(0o644)).unwrap();

        let mut db = CalendarDb::open(&db_path).unwrap();
        db.insert_event("Test", 100, 200, false, 1).unwrap();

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
    fn default_db_path_uses_nusa_island_calendar_db() {
        let p = default_db_path();
        assert_eq!(p.file_name().and_then(|s| s.to_str()), Some("calendar.db"));
        assert_eq!(
            p.parent().and_then(|s| s.file_name()).and_then(|s| s.to_str()),
            Some("nusa-island")
        );
    }
}
