//! Tải, kiểm tra, giải mã và cache ảnh bìa bài hát (Mốc 2, T6, Q3).
//!
//! - `file://`: đọc và giải mã trực tiếp tại chỗ bằng `gdk::Texture::from_bytes`, không chép vào cache.
//! - `http://` / `https://`: kiểm cache hit tại `$XDG_CACHE_HOME/nusa-island/art/<sha256>` trước,
//!   nếu chưa có thì tải bất đồng bộ qua `gio::File` với giới hạn **4 MiB** và **5 giây**,
//!   giải mã thành công mới ghi cache và dọn còn tối đa **64 file** cũ nhất theo `mtime`.
//! - Scheme khác hoặc lỗi giải mã → trả lỗi để tầng state giữ `art = None` (ảnh mặc định).

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, SystemTime};

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

/// Giới hạn kích thước ảnh bìa tối đa (4 MiB, Q3).
pub(super) const MAX_ART_BYTES: usize = 4 * 1024 * 1024;
/// Thời gian chờ tối đa khi tải ảnh bìa (5 giây, Q3).
pub(super) const ART_TIMEOUT_MS: u64 = 5000;
/// Số file cache tối đa giữ lại trên đĩa (Q3).
pub(super) const MAX_CACHE_FILES: usize = 64;

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Lỗi khi nạp/giải mã ảnh bìa (chỉ dùng nội bộ để ghi log mức `debug`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ArtError {
    UnsupportedScheme,
    InvalidUri,
    TooLarge,
    Cancelled,
    Decode(String),
    Io(String),
}

impl std::fmt::Display for ArtError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedScheme => write!(f, "unsupported art uri scheme"),
            Self::InvalidUri => write!(f, "invalid art file uri"),
            Self::TooLarge => write!(f, "art exceeds 4 MiB limit"),
            Self::Cancelled => write!(f, "art fetch cancelled"),
            Self::Decode(msg) => write!(f, "art decode skipped: {msg}"),
            Self::Io(msg) => write!(f, "art io skipped: {msg}"),
        }
    }
}

/// Quản lý thư mục cache ảnh bìa (`$XDG_CACHE_HOME/nusa-island/art/<sha256>`).
#[derive(Debug, Clone)]
pub(super) struct ArtCache {
    dir: PathBuf,
}

impl ArtCache {
    /// Đường dẫn cache mặc định theo chuẩn XDG (fallback `$HOME/.cache/nusa-island/art`).
    pub(super) fn default_dir() -> Self {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|v| !v.is_empty())
                    .map(|h| PathBuf::from(h).join(".cache"))
            })
            .unwrap_or_else(std::env::temp_dir);
        Self {
            dir: base.join("nusa-island").join("art"),
        }
    }

    /// Tạo `ArtCache` tại thư mục chỉ định (dùng trong unit test).
    #[allow(dead_code)] // Dùng bởi test và view/ nếu cần.
    pub(super) fn with_dir(dir: PathBuf) -> Self {
        Self { dir }
    }

    #[allow(dead_code)]
    pub(super) fn dir(&self) -> &Path {
        &self.dir
    }

    /// Tên file cache ổn định theo SHA-256 của URL (không thêm crate băm ngoài `glib`).
    pub(super) fn path_for_url(&self, url: &str) -> PathBuf {
        let hash = glib::compute_checksum_for_string(glib::ChecksumType::Sha256, url)
            .expect("sha256 checksum luôn có trong glib");
        self.dir.join(hash.as_str())
    }

    /// Xoá bớt file cũ nhất theo `mtime` nếu số lượng file thường vượt [`MAX_CACHE_FILES`].
    pub(super) fn evict_if_needed(&self) -> Result<(), ArtError> {
        self.evict_to_limit(MAX_CACHE_FILES)
    }

    fn evict_to_limit(&self, limit: usize) -> Result<(), ArtError> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Ok(());
        };
        let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'))
            {
                continue;
            }
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            files.push((mtime, path));
        }
        if files.len() <= limit {
            return Ok(());
        }
        files.sort_by(|(t1, p1), (t2, p2)| t1.cmp(t2).then_with(|| p1.cmp(p2)));
        let to_remove = files.len() - limit;
        for (_, path) in files.into_iter().take(to_remove) {
            let _ = std::fs::remove_file(path);
        }
        Ok(())
    }

    fn write_atomic(&self, dest: &Path, bytes: &[u8]) -> Result<(), ArtError> {
        std::fs::create_dir_all(&self.dir).map_err(|e| ArtError::Io(e.to_string()))?;
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = self.dir.join(format!(".tmp-{}-{seq}", std::process::id()));
        std::fs::write(&tmp, bytes).map_err(|e| ArtError::Io(e.to_string()))?;
        if let Err(e) = std::fs::rename(&tmp, dest) {
            let _ = std::fs::remove_file(&tmp);
            return Err(ArtError::Io(e.to_string()));
        }
        Ok(())
    }
}

/// Kiểm tra giải mã ảnh bằng `gdk::Texture::from_bytes` (bảo đảm dữ liệu là ảnh hợp lệ).
#[allow(dead_code)] // Tái sử dụng bởi view/ (T7–T9) khi nạp ảnh vào GTK.
pub(super) fn decode_texture(bytes: &[u8]) -> Result<gdk::Texture, ArtError> {
    if bytes.len() > MAX_ART_BYTES {
        return Err(ArtError::TooLarge);
    }
    let gbytes = glib::Bytes::from(bytes);
    gdk::Texture::from_bytes(&gbytes).map_err(|e| ArtError::Decode(e.to_string()))
}

/// Tải và xác thực ảnh bìa theo Q3; tự áp timeout 5 giây lên `cancellable`.
pub(super) async fn load_art(
    url: &str,
    cache: &ArtCache,
    cancellable: &gio::Cancellable,
) -> Result<String, ArtError> {
    load_art_with_timeout(url, cache, cancellable, Duration::from_millis(ART_TIMEOUT_MS)).await
}

async fn load_art_with_timeout(
    url: &str,
    cache: &ArtCache,
    cancellable: &gio::Cancellable,
    timeout: Duration,
) -> Result<String, ArtError> {
    if cancellable.is_cancelled() {
        return Err(ArtError::Cancelled);
    }

    if url.starts_with("file://") {
        let file = gio::File::for_uri(url);
        let path = file.path().ok_or(ArtError::InvalidUri)?;
        let bytes = read_file_with_timeout(&file, cancellable, timeout).await?;
        let _tex = decode_texture(&bytes)?;
        return Ok(path.to_string_lossy().into_owned());
    }

    if url.starts_with("http://") || url.starts_with("https://") {
        let cache_path = cache.path_for_url(url);
        if cache_path.is_file() {
            if let Ok(cached_bytes) = read_local_capped(&cache_path, MAX_ART_BYTES)
                && decode_texture(&cached_bytes).is_ok()
            {
                return Ok(cache_path.to_string_lossy().into_owned());
            }
            let _ = std::fs::remove_file(&cache_path);
        }

        let file = gio::File::for_uri(url);
        let bytes = read_file_with_timeout(&file, cancellable, timeout).await?;
        let _tex = decode_texture(&bytes)?;
        if cancellable.is_cancelled() {
            return Err(ArtError::Cancelled);
        }
        cache.write_atomic(&cache_path, &bytes)?;
        cache.evict_if_needed()?;
        return Ok(cache_path.to_string_lossy().into_owned());
    }

    Err(ArtError::UnsupportedScheme)
}

fn read_local_capped(path: &Path, max_bytes: usize) -> Result<Vec<u8>, ArtError> {
    let meta = std::fs::metadata(path).map_err(|e| ArtError::Io(e.to_string()))?;
    if meta.len() > max_bytes as u64 {
        return Err(ArtError::TooLarge);
    }
    let bytes = std::fs::read(path).map_err(|e| ArtError::Io(e.to_string()))?;
    if bytes.len() > max_bytes {
        return Err(ArtError::TooLarge);
    }
    Ok(bytes)
}

async fn read_file_with_timeout(
    file: &gio::File,
    cancellable: &gio::Cancellable,
    timeout: Duration,
) -> Result<Vec<u8>, ArtError> {
    let cancel_for_timer = cancellable.clone();
    let timer_fired = Arc::new(AtomicBool::new(false));
    let fired_flag = Arc::clone(&timer_fired);
    let source_id = attach_thread_default_timeout(timeout, move || {
        fired_flag.store(true, Ordering::Release);
        cancel_for_timer.cancel();
    });
    let _guard = SourceGuard(Some(source_id));

    let res = read_gio_file_capped(file, cancellable, MAX_ART_BYTES).await;
    if timer_fired.load(Ordering::Acquire) && matches!(res, Err(ArtError::Cancelled)) {
        return Err(ArtError::Io("timed out".into()));
    }
    res
}

async fn read_gio_file_capped(
    file: &gio::File,
    cancellable: &gio::Cancellable,
    max_bytes: usize,
) -> Result<Vec<u8>, ArtError> {
    let stream = gio_read_open(file, cancellable).await?;
    let mut out = Vec::new();
    const CHUNK_SIZE: usize = 64 * 1024;
    loop {
        if cancellable.is_cancelled() {
            return Err(ArtError::Cancelled);
        }
        let chunk = gio_read_chunk(&stream, CHUNK_SIZE, cancellable).await?;
        if chunk.is_empty() {
            break;
        }
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(ArtError::TooLarge);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

/// Quản lý yêu cầu tải ảnh hiện tại để huỷ ngay khi đổi bài.
#[derive(Default)]
pub(super) struct ArtLoader {
    current: Option<(u64, gio::Cancellable)>,
}

impl ArtLoader {
    pub(super) fn begin(&mut self, id: u64) -> gio::Cancellable {
        self.cancel();
        let cancellable = gio::Cancellable::new();
        self.current = Some((id, cancellable.clone()));
        cancellable
    }

    pub(super) fn cancel(&mut self) {
        if let Some((_, cancellable)) = self.current.take() {
            cancellable.cancel();
        }
    }

    pub(super) fn finish(&mut self, id: u64) {
        if self.current.as_ref().is_some_and(|(cur, _)| *cur == id) {
            self.current = None;
        }
    }
}

impl Drop for ArtLoader {
    fn drop(&mut self) {
        self.cancel();
    }
}

struct SourceGuard(Option<glib::SourceId>);

impl Drop for SourceGuard {
    fn drop(&mut self) {
        if let Some(id) = self.0.take() {
            // Nếu source đã tự huỷ sau khi chạy, `Source::destroy` trên source đã xong vẫn an toàn
            // nhưng kiểm tra `MainContext::find_source_by_id` tránh cảnh báo GLib.
            let ctx = glib::MainContext::ref_thread_default();
            if let Some(source) = ctx.find_source_by_id(&id) {
                source.destroy();
            }
        }
    }
}

fn attach_thread_default_timeout(
    delay: Duration,
    f: impl FnOnce() + Send + 'static,
) -> glib::SourceId {
    let ctx = glib::MainContext::ref_thread_default();
    let mut cell = Some(f);
    let source = glib::timeout_source_new(delay, None, glib::Priority::DEFAULT, move || {
        if let Some(cb) = cell.take() {
            cb();
        }
        glib::ControlFlow::Break
    });
    source.attach(Some(&ctx))
}

struct Slot<T> {
    result: Option<T>,
    waker: Option<Waker>,
}

struct CallbackFuture<T> {
    slot: Rc<std::cell::RefCell<Slot<T>>>,
}

impl<T> Future for CallbackFuture<T> {
    type Output = T;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut slot = self.slot.borrow_mut();
        if let Some(val) = slot.result.take() {
            Poll::Ready(val)
        } else {
            slot.waker = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

fn map_gio_error(err: glib::Error) -> ArtError {
    if err.matches(gio::IOErrorEnum::Cancelled) {
        ArtError::Cancelled
    } else {
        ArtError::Io(err.to_string())
    }
}

fn gio_read_open(
    file: &gio::File,
    cancellable: &gio::Cancellable,
) -> impl Future<Output = Result<gio::FileInputStream, ArtError>> {
    let slot = Rc::new(std::cell::RefCell::new(Slot {
        result: None,
        waker: None,
    }));
    let slot_cb = Rc::clone(&slot);
    file.read_async(glib::Priority::DEFAULT, Some(cancellable), move |res| {
        let mut inner = slot_cb.borrow_mut();
        inner.result = Some(res.map_err(map_gio_error));
        if let Some(w) = inner.waker.take() {
            w.wake();
        }
    });
    CallbackFuture { slot }
}

fn gio_read_chunk(
    stream: &gio::FileInputStream,
    count: usize,
    cancellable: &gio::Cancellable,
) -> impl Future<Output = Result<glib::Bytes, ArtError>> {
    let slot = Rc::new(std::cell::RefCell::new(Slot {
        result: None,
        waker: None,
    }));
    let slot_cb = Rc::clone(&slot);
    stream.read_bytes_async(count, glib::Priority::DEFAULT, Some(cancellable), move |res| {
        let mut inner = slot_cb.borrow_mut();
        inner.result = Some(res.map_err(map_gio_error));
        if let Some(w) = inner.waker.take() {
            w.wake();
        }
    });
    CallbackFuture { slot }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PNG 1×1 pixel RGB hợp lệ tối thiểu để test `gdk::Texture::from_bytes` không cần tải mạng.
    const VALID_PNG_1X1: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
        b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, b'I', b'D', b'A', b'T', 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82,
    ];

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "nusa-art-test-{tag}-{}-{seq}",
                std::process::id()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn run_local<F: Future>(fut: F) -> F::Output {
        let ctx = glib::MainContext::new();
        ctx.with_thread_default(|| ctx.block_on(fut)).unwrap()
    }

    #[test]
    fn cache_path_is_stable_sha256() {
        let cache = ArtCache::with_dir(PathBuf::from("/tmp/cache-art-test"));
        let p1 = cache.path_for_url("https://example.com/cover.png");
        let p2 = cache.path_for_url("https://example.com/cover.png");
        let p3 = cache.path_for_url("https://example.com/other.png");
        assert_eq!(p1, p2);
        assert_ne!(p1, p3);
        let name = p1.file_name().unwrap().to_str().unwrap();
        assert_eq!(name.len(), 64);
        assert!(name.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn eviction_removes_oldest_files_above_64() {
        let tmp = TempDir::new("evict");
        let cache = ArtCache::with_dir(tmp.0.clone());
        let base_time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for i in 0..68_u64 {
            let path = tmp.0.join(format!("file-{i:03}"));
            std::fs::write(&path, b"x").unwrap();
            let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
            f.set_modified(base_time + Duration::from_secs(i * 10)).unwrap();
        }
        cache.evict_if_needed().unwrap();
        let remaining: Vec<_> = std::fs::read_dir(&tmp.0)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(remaining.len(), 64);
        for old in ["file-000", "file-001", "file-002", "file-003"] {
            assert!(!remaining.contains(&old.to_owned()), "file cũ {old} phải bị xoá");
        }
        assert!(remaining.contains(&"file-004".to_owned()));
        assert!(remaining.contains(&"file-067".to_owned()));
    }

    #[test]
    fn file_uri_resolves_directly_without_copying_to_cache() {
        let tmp = TempDir::new("file-uri");
        let cache_dir = tmp.0.join("cache");
        let cache = ArtCache::with_dir(cache_dir.clone());
        let img_path = tmp.0.join("cover.png");
        std::fs::write(&img_path, VALID_PNG_1X1).unwrap();
        let uri = gio::File::for_path(&img_path).uri();
        let cancel = gio::Cancellable::new();

        let res = run_local(load_art(&uri, &cache, &cancel));
        assert_eq!(res, Ok(img_path.to_string_lossy().into_owned()));
        assert!(
            !cache_dir.exists(),
            "file:// không được chép vào thư mục cache"
        );
    }

    #[test]
    fn rejects_oversized_invalid_unsupported_and_cancelled_requests() {
        let tmp = TempDir::new("rejects");
        let cache = ArtCache::with_dir(tmp.0.join("cache"));

        // Quá 4 MiB.
        let big_path = tmp.0.join("big.png");
        let big_bytes = vec![0_u8; MAX_ART_BYTES + 128];
        std::fs::write(&big_path, big_bytes).unwrap();
        let big_uri = gio::File::for_path(&big_path).uri();
        let res_big = run_local(load_art(&big_uri, &cache, &gio::Cancellable::new()));
        assert_eq!(res_big, Err(ArtError::TooLarge));

        // Giải mã hỏng → ArtError::Decode.
        let bad_path = tmp.0.join("corrupt.png");
        std::fs::write(&bad_path, b"not a valid image").unwrap();
        let bad_uri = gio::File::for_path(&bad_path).uri();
        let res_bad = run_local(load_art(&bad_uri, &cache, &gio::Cancellable::new()));
        assert!(matches!(res_bad, Err(ArtError::Decode(_))), "{res_bad:?}");

        // Scheme không hỗ trợ.
        let res_scheme = run_local(load_art(
            "data:image/png;base64,AAAA",
            &cache,
            &gio::Cancellable::new(),
        ));
        assert_eq!(res_scheme, Err(ArtError::UnsupportedScheme));

        // Bị huỷ trước/giữa chừng qua Cancellable.
        let cancel = gio::Cancellable::new();
        cancel.cancel();
        let ok_path = tmp.0.join("ok.png");
        std::fs::write(&ok_path, VALID_PNG_1X1).unwrap();
        let ok_uri = gio::File::for_path(&ok_path).uri();
        let res_cancel = run_local(load_art(&ok_uri, &cache, &cancel));
        assert_eq!(res_cancel, Err(ArtError::Cancelled));
    }

    #[test]
    fn http_cache_hit_returns_cached_file_without_network() {
        let tmp = TempDir::new("http-hit");
        let cache = ArtCache::with_dir(tmp.0.clone());
        let url = "https://example.com/album/cover.png";
        let cached = cache.path_for_url(url);
        cache.write_atomic(&cached, VALID_PNG_1X1).unwrap();

        let res = run_local(load_art(url, &cache, &gio::Cancellable::new()));
        assert_eq!(res, Ok(cached.to_string_lossy().into_owned()));
        assert_eq!(cache.dir(), tmp.0.as_path());
    }

    #[test]
    fn art_loader_cancels_previous_request_and_default_dir_is_non_empty() {
        let mut loader = ArtLoader::default();
        let c1 = loader.begin(1);
        assert!(!c1.is_cancelled());
        let c2 = loader.begin(2);
        assert!(c1.is_cancelled(), "begin(2) phải huỷ yêu cầu 1 trước đó");
        assert!(!c2.is_cancelled());
        loader.finish(1);
        assert!(!c2.is_cancelled(), "finish(1) cũ không được đụng yêu cầu 2");
        loader.finish(2);
        loader.cancel();

        let default_cache = ArtCache::default_dir();
        assert!(default_cache.dir().ends_with("nusa-island/art"));
    }

    #[test]
    fn art_error_display_and_decode_size_guard_work() {
        assert!(ArtError::UnsupportedScheme.to_string().contains("scheme"));
        assert!(ArtError::InvalidUri.to_string().contains("uri"));
        assert!(ArtError::TooLarge.to_string().contains("4 MiB"));
        assert!(ArtError::Cancelled.to_string().contains("cancelled"));
        assert!(ArtError::Decode("bad".into()).to_string().contains("bad"));
        assert!(ArtError::Io("disk".into()).to_string().contains("disk"));

        let oversized = vec![0_u8; MAX_ART_BYTES + 1];
        assert_eq!(decode_texture(&oversized), Err(ArtError::TooLarge));

        // Đường dẫn file:// không hợp lệ hoặc file không tồn tại, và evict trên thư mục chưa có.
        let cache = ArtCache::with_dir(PathBuf::from("/tmp/nusa-art-missing-dir-check"));
        assert_eq!(cache.evict_if_needed(), Ok(()));
        let invalid_res = run_local(load_art("file://", &cache, &gio::Cancellable::new()));
        assert_eq!(invalid_res, Err(ArtError::InvalidUri));
        let missing_res = run_local(load_art(
            "file:///tmp/nusa-art-definitely-missing-xyz.png",
            &cache,
            &gio::Cancellable::new(),
        ));
        assert!(matches!(missing_res, Err(ArtError::Io(_))));
    }

    #[test]
    fn eviction_at_exact_64_keeps_all_and_ignores_dotfiles_and_concurrent_cancel() {
        let tmp = TempDir::new("exact64");
        let cache = ArtCache::with_dir(tmp.0.clone());
        let base_time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);

        // Đúng 64 file thường + 2 file ẩn `.tmp-*`: không được xoá file nào.
        for i in 0..64_u64 {
            let path = tmp.0.join(format!("item-{i:03}"));
            std::fs::write(&path, b"x").unwrap();
            let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
            f.set_modified(base_time + Duration::from_secs(i)).unwrap();
        }
        std::fs::write(tmp.0.join(".tmp-inprogress"), b"tmp").unwrap();
        cache.evict_if_needed().unwrap();
        let regular_count = std::fs::read_dir(&tmp.0)
            .unwrap()
            .filter(|e| {
                !e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with('.')
            })
            .count();
        assert_eq!(regular_count, 64);
        assert!(tmp.0.join(".tmp-inprogress").exists());

        // Đúng biên 4 MiB không bị TooLarge ở bộ kiểm kích thước; 4 MiB + 1 bị từ chối.
        let exact_4mib = vec![0_u8; MAX_ART_BYTES];
        assert!(matches!(decode_texture(&exact_4mib), Err(ArtError::Decode(_))));
        let over_4mib = vec![0_u8; MAX_ART_BYTES + 1];
        assert_eq!(decode_texture(&over_4mib), Err(ArtError::TooLarge));

        // Huỷ đồng thời giữa lúc 2 tác vụ load_art chạy trên MainContext qua ArtLoader.
        let img1 = tmp.0.join("c1.png");
        let img2 = tmp.0.join("c2.png");
        std::fs::write(&img1, VALID_PNG_1X1).unwrap();
        std::fs::write(&img2, VALID_PNG_1X1).unwrap();
        let uri1 = gio::File::for_path(&img1).uri();
        let uri2 = gio::File::for_path(&img2).uri();

        let ctx = glib::MainContext::new();
        let (r1, r2) = ctx
            .with_thread_default(|| {
                ctx.block_on(async {
                    let mut loader = ArtLoader::default();
                    let c1 = loader.begin(1);
                    let f1 = load_art(&uri1, &cache, &c1);
                    let c2 = loader.begin(2); // Huỷ c1 trước khi f1 xong.
                    let f2 = load_art(&uri2, &cache, &c2);
                    (f1.await, f2.await)
                })
            })
            .unwrap();
        assert_eq!(r1, Err(ArtError::Cancelled));
        assert_eq!(r2, Ok(img2.to_string_lossy().into_owned()));
    }
}
