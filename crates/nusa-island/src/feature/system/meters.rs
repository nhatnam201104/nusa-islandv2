//! Bộ phân tích thuần `/proc/stat` và `/proc/meminfo` cùng bộ đệm vòng cho biểu đồ CPU/RAM (Mốc 3).
//!
//! Không phụ thuộc GTK hay GLib; mọi phép tính dùng số nguyên an toàn, không panic khi gặp dữ liệu lạ.

/// Số mẫu lịch sử cho biểu đồ đường CPU (`HomeSlot::Meters`).
pub const CPU_SAMPLES: usize = 14;
/// Số mẫu lịch sử cho biểu đồ miền RAM (`HomeSlot::Meters`).
pub const RAM_SAMPLES: usize = 10;

/// Tổng nhịp CPU đọc từ dòng `cpu ` đầu tiên trong `/proc/stat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CpuTicks {
    pub active: u64,
    pub total: u64,
}

/// Bản chụp dữ liệu hiển thị cho `view/meters.rs` (`HomeSlot::Meters`).
#[derive(Debug, Clone, PartialEq)]
pub struct MetersSnapshot {
    pub cpu_pct: u8,
    pub ram_pct: u8,
    /// Luôn đủ [`CPU_SAMPLES`] phần tử trong `[0.0, 1.0]` theo thứ tự cũ → mới.
    pub cpu_samples: Vec<f64>,
    /// Luôn đủ [`RAM_SAMPLES`] phần tử trong `[0.0, 1.0]` theo thứ tự cũ → mới.
    pub ram_samples: Vec<f64>,
}

impl Default for MetersSnapshot {
    fn default() -> Self {
        Self {
            cpu_pct: 0,
            ram_pct: 0,
            cpu_samples: vec![0.0; CPU_SAMPLES],
            ram_samples: vec![0.0; RAM_SAMPLES],
        }
    }
}

/// Bộ đệm vòng kích thước cố định lưu mẫu chuẩn hoá trong `[0.0, 1.0]`.
#[derive(Debug, Clone, PartialEq)]
pub struct SampleRing<const N: usize> {
    buf: [f64; N],
    head: usize,
}

impl<const N: usize> Default for SampleRing<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> SampleRing<N> {
    /// Khởi tạo bộ đệm được điền sẵn `0.0` để sparkline luôn đủ điểm ngay từ khung đầu.
    pub const fn new() -> Self {
        Self {
            buf: [0.0; N],
            head: 0,
        }
    }

    /// Đẩy thêm một phần trăm (`0..=100`, tự kẹp về `100`) vào cuối bộ đệm vòng.
    pub fn push_percent(&mut self, percent: u8) {
        if N == 0 {
            return;
        }
        let norm = f64::from(percent.min(100)) / 100.0;
        self.buf[self.head] = norm;
        self.head = (self.head + 1) % N;
    }

    /// Trả về các mẫu theo đúng thứ tự thời gian (cũ nhất → mới nhất).
    pub fn to_vec(&self) -> Vec<f64> {
        let mut out = Vec::with_capacity(N);
        for i in 0..N {
            out.push(self.buf[(self.head + i) % N]);
        }
        out
    }
}

/// Phân tích dòng tổng `cpu ...` đầu tiên của `/proc/stat`.
///
/// Đọc 8 trường chuẩn: `user`, `nice`, `system`, `idle`, `iowait`, `irq`, `softirq`, `steal`.
/// Thiếu dòng, thiếu cột hoặc giá trị không phải số sẽ trả `None` thay vì panic.
pub fn parse_cpu_stat(contents: &str) -> Option<CpuTicks> {
    let line = contents
        .lines()
        .find(|line| line.split_whitespace().next() == Some("cpu"))?;
    let mut parts = line.split_whitespace();
    let _label = parts.next()?;

    let user = parts.next()?.parse::<u64>().ok()?;
    let nice = parts.next()?.parse::<u64>().ok()?;
    let system = parts.next()?.parse::<u64>().ok()?;
    let idle = parts.next()?.parse::<u64>().ok()?;
    let iowait = parts.next()?.parse::<u64>().ok()?;
    let irq = parts.next()?.parse::<u64>().ok()?;
    let softirq = parts.next()?.parse::<u64>().ok()?;
    let steal = parts.next()?.parse::<u64>().ok()?;

    let active = user
        .saturating_add(nice)
        .saturating_add(system)
        .saturating_add(irq)
        .saturating_add(softirq)
        .saturating_add(steal);
    let total = active.saturating_add(idle).saturating_add(iowait);
    Some(CpuTicks { active, total })
}

/// Tính phần trăm CPU sử dụng giữa hai bản chụp `/proc/stat`.
///
/// Trả `0` nếu `total_delta == 0` hoặc bộ đếm bị quay vòng / reset (`curr.total < prev.total`).
pub fn cpu_percent(prev: CpuTicks, curr: CpuTicks) -> u8 {
    if curr.total < prev.total || curr.active < prev.active {
        return 0;
    }
    let total_delta = curr.total - prev.total;
    if total_delta == 0 {
        return 0;
    }
    let active_delta = curr.active - prev.active;
    let pct = (u128::from(active_delta).saturating_mul(100)) / u128::from(total_delta);
    pct.min(100) as u8
}

/// Tính phần trăm CPU khi mẫu trước có thể chưa tồn tại (mẫu đầu tiên luôn trả `0`).
pub fn cpu_percent_since(prev: Option<CpuTicks>, curr: CpuTicks) -> u8 {
    match prev {
        Some(p) => cpu_percent(p, curr),
        None => 0,
    }
}

/// Phân tích `/proc/meminfo` để lấy phần trăm RAM đã dùng (`0..=100`).
///
/// Ưu tiên `MemAvailable`; nếu vắng mặt (kernel cũ), tính dự phòng bằng
/// `MemFree + Buffers + Cached + SReclaimable`. Trả `None` nếu `MemTotal == 0` hoặc thiếu dữ liệu.
pub fn parse_meminfo_percent(contents: &str) -> Option<u8> {
    let mut mem_total: Option<u64> = None;
    let mut mem_available: Option<u64> = None;
    let mut mem_free: Option<u64> = None;
    let mut buffers: Option<u64> = None;
    let mut cached: Option<u64> = None;
    let mut sreclaimable: Option<u64> = None;

    for line in contents.lines() {
        let Some((key, rest)) = line.split_once(':') else {
            continue;
        };
        let Some(val_str) = rest.split_whitespace().next() else {
            continue;
        };
        let Ok(val) = val_str.parse::<u64>() else {
            continue;
        };
        match key.trim() {
            "MemTotal" => mem_total = Some(val),
            "MemAvailable" => mem_available = Some(val),
            "MemFree" => mem_free = Some(val),
            "Buffers" => buffers = Some(val),
            "Cached" => cached = Some(val),
            "SReclaimable" => sreclaimable = Some(val),
            _ => {}
        }
    }

    let total = mem_total.filter(|&v| v > 0)?;
    let avail = match mem_available {
        Some(a) => a,
        None => {
            // Cần ít nhất MemFree khi không có MemAvailable để tránh báo 100% giả trên file rỗng.
            let free = mem_free?;
            free.saturating_add(buffers.unwrap_or(0))
                .saturating_add(cached.unwrap_or(0))
                .saturating_add(sreclaimable.unwrap_or(0))
        }
    };
    let used = total.saturating_sub(avail);
    let pct = (u128::from(used).saturating_mul(100)) / u128::from(total);
    Some(pct.min(100) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_proc_stat_and_computes_delta() {
        let s1 = "cpu  1000 100 300 8500 100 0 0 0 0 0\ncpu0 500 50 150 4250 50 0 0 0 0 0\n";
        let s2 = "cpu  1400 100 400 8950 150 0 0 0 0 0\ncpu0 700 50 200 4475 75 0 0 0 0 0\n";
        let t1 = parse_cpu_stat(s1).unwrap();
        let t2 = parse_cpu_stat(s2).unwrap();
        // t1: active=1400, total=10000; t2: active=1900, total=11000 => delta 500/1000 = 50%
        assert_eq!(t1, CpuTicks { active: 1400, total: 10000 });
        assert_eq!(t2, CpuTicks { active: 1900, total: 11000 });
        assert_eq!(cpu_percent(t1, t2), 50);
        // Mẫu đầu tiên chưa có prev → delta = 0.
        assert_eq!(cpu_percent_since(None, t1), 0);
        assert_eq!(cpu_percent_since(Some(t1), t2), 50);
    }

    #[test]
    fn cpu_percent_handles_zero_delta_wrap_reset_and_clamp() {
        let same = CpuTicks { active: 500, total: 1000 };
        assert_eq!(cpu_percent(same, same), 0);

        // Bộ đếm bị reset / quay vòng (curr.total < prev.total hoặc curr.active < prev.active).
        assert_eq!(
            cpu_percent(
                CpuTicks { active: 500, total: 1000 },
                CpuTicks { active: 100, total: 400 }
            ),
            0
        );
        assert_eq!(
            cpu_percent(
                CpuTicks { active: 500, total: 1000 },
                CpuTicks { active: 400, total: 1200 }
            ),
            0
        );

        // Kẹp không vượt 100%.
        assert_eq!(
            cpu_percent(
                CpuTicks { active: 100, total: 1000 },
                CpuTicks { active: 500, total: 1200 }
            ),
            100
        );
    }

    #[test]
    fn parse_cpu_stat_rejects_malformed_and_short_lines() {
        assert_eq!(parse_cpu_stat(""), None);
        assert_eq!(parse_cpu_stat("cpu0 1 2 3 4 5 6 7 8"), None);
        assert_eq!(parse_cpu_stat("cpu 1 2 3"), None);
        assert_eq!(parse_cpu_stat("cpu 1 2 3 4 5 6 7"), None);
        assert_eq!(parse_cpu_stat("cpu 1 2 nope 4 5 6 7 8"), None);
    }

    #[test]
    fn parse_meminfo_handles_available_fallback_and_errors() {
        let with_avail = "\
MemTotal:       16000000 kB
MemFree:         2000000 kB
MemAvailable:    6400000 kB
Buffers:          500000 kB
";
        // (16_000_000 - 6_400_000) / 16_000_000 = 60%
        assert_eq!(parse_meminfo_percent(with_avail), Some(60));

        // Không có MemAvailable → dùng MemFree + Buffers + Cached + SReclaimable.
        let without_avail = "\
MemTotal:       1000000 kB
MemFree:         100000 kB
Buffers:          50000 kB
Cached:          100000 kB
SReclaimable:     50000 kB
";
        // avail = 300_000 => used = 700_000 => 70%
        assert_eq!(parse_meminfo_percent(without_avail), Some(70));

        // Trường hợp lỗi / thiếu MemTotal / MemTotal = 0 / không có MemFree.
        assert_eq!(parse_meminfo_percent(""), None);
        assert_eq!(parse_meminfo_percent("MemTotal: 0 kB\nMemAvailable: 0 kB\n"), None);
        assert_eq!(parse_meminfo_percent("MemTotal: abc kB\nMemAvailable: 10 kB\n"), None);
        assert_eq!(parse_meminfo_percent("MemTotal: 1000 kB\nBuffers: 100 kB\n"), None);

        // MemAvailable > MemTotal → kẹp 0%.
        assert_eq!(
            parse_meminfo_percent("MemTotal: 1000 kB\nMemAvailable: 2000 kB\n"),
            Some(0)
        );
    }

    #[test]
    fn sample_ring_maintains_fixed_order_and_clamps_percent() {
        let mut ring = SampleRing::<4>::new();
        assert_eq!(ring.to_vec(), vec![0.0, 0.0, 0.0, 0.0]);
        ring.push_percent(10);
        ring.push_percent(25);
        ring.push_percent(50);
        ring.push_percent(75);
        assert_eq!(ring.to_vec(), vec![0.10, 0.25, 0.50, 0.75]);
        ring.push_percent(140);
        assert_eq!(ring.to_vec(), vec![0.25, 0.50, 0.75, 1.0]);

        let snap = MetersSnapshot::default();
        assert_eq!(snap.cpu_samples.len(), CPU_SAMPLES);
        assert_eq!(snap.ram_samples.len(), RAM_SAMPLES);
    }

    #[test]
    fn handles_extreme_proc_values_zero_totals_10_cols_and_ring_capacities() {
        // Hỗ trợ 10 cột chuẩn Linux (có guest, guest_nice), tab/CRLF và bỏ qua cpu0.
        let ten_col = "cpu0 1 2 3 4 5 6 7 8 9 10\r\ncpu\t1000\t0\t500\t8500\t0\t0\t0\t0\t99\t99\r\n";
        let ticks = parse_cpu_stat(ten_col).unwrap();
        assert_eq!(
            ticks,
            CpuTicks {
                active: 1500,
                total: 10000
            }
        );

        // Toàn bộ bộ đếm bằng 0 → 0% và không chia cho 0.
        let zero = parse_cpu_stat("cpu  0 0 0 0 0 0 0 0").unwrap();
        assert_eq!(zero, CpuTicks { active: 0, total: 0 });
        assert_eq!(cpu_percent(zero, zero), 0);

        // Giá trị cực đại u64::MAX không gây tràn số hay panic.
        let max_stat = format!("cpu  {} 100 0 0 0 0 0 0", u64::MAX);
        let max_ticks = parse_cpu_stat(&max_stat).unwrap();
        assert_eq!(max_ticks.active, u64::MAX);
        assert_eq!(max_ticks.total, u64::MAX);
        assert_eq!(cpu_percent(zero, max_ticks), 100);

        // /proc/meminfo thiếu MemAvailable và thiếu Buffers/Cached/SReclaimable → vẫn tính theo MemFree.
        assert_eq!(
            parse_meminfo_percent("MemTotal: 1000 kB\nMemFree: 250 kB\n"),
            Some(75)
        );
        // Giá trị cực đại u64::MAX và tràn tổng dự phòng không panic.
        let huge_mem = format!(
            "MemTotal: {} kB\nMemFree: {} kB\nBuffers: 500 kB\nCached: 500 kB\n",
            u64::MAX,
            u64::MAX
        );
        assert_eq!(parse_meminfo_percent(&huge_mem), Some(0));
        let huge_used = format!("MemTotal: {} kB\nMemAvailable: 0 kB\n", u64::MAX);
        assert_eq!(parse_meminfo_percent(&huge_used), Some(100));

        // Kiểm tra bất biến dung lượng vòng 14 (CPU) và 10 (RAM) khi đẩy quá nhiều mẫu.
        let mut cpu_ring = SampleRing::<CPU_SAMPLES>::new();
        let mut ram_ring = SampleRing::<RAM_SAMPLES>::new();
        for p in 1u8..=50 {
            cpu_ring.push_percent(p);
            ram_ring.push_percent(p);
        }
        let cpu_vec = cpu_ring.to_vec();
        let ram_vec = ram_ring.to_vec();
        assert_eq!(cpu_vec.len(), 14);
        assert_eq!(ram_vec.len(), 10);
        assert_eq!(
            cpu_vec,
            (37..=50).map(|p| f64::from(p) / 100.0).collect::<Vec<_>>()
        );
        assert_eq!(
            ram_vec,
            (41..=50).map(|p| f64::from(p) / 100.0).collect::<Vec<_>>()
        );

        // Bộ đệm rỗng kích thước 0 không panic.
        let mut empty_ring = SampleRing::<0>::new();
        empty_ring.push_percent(50);
        assert!(empty_ring.to_vec().is_empty());
    }
}
