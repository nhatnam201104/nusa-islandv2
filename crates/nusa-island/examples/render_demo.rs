//! Vẽ chuyển động notch ra các khung SVG để xem `shape` + `motion` trước khi có cửa sổ GTK (T3).
//!
//! Dùng: `cargo run --example render_demo -- <thư_mục_ra> [fps] [kịch_bản]`
//! Kịch bản `tour` (mặc định): thu gọn → home → music → thu gọn → viên nang → thu gọn.
//! Kịch bản `open-home`: chỉ mở home tại khung 43 @30 fps, khớp thời điểm mở trong video tham khảo.
//! Khung nét đứt: dải kính Rust sẽ gửi extension (tin `glass`), chỉ khi đã đứng yên (S12).

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use nusa_island::metrics::{SURFACE_HEIGHT, SURFACE_WIDTH, View};
use nusa_island::motion::Tween;
use nusa_island::protocol::DockSize;
use nusa_island::shape::{self, Fill, Outline, Point, Segment};

struct Cue {
    at_s: f64,
    target: Outline,
    label: &'static str,
}

fn tour() -> (Vec<Cue>, f64) {
    let cue = |at_s, target, label| Cue {
        at_s,
        target,
        label,
    };
    let cues = vec![
        cue(0.0, Outline::collapsed(), "collapsed"),
        cue(0.4, Outline::expanded(View::Home), "open: home"),
        cue(1.3, Outline::expanded(View::Music), "switch: music"),
        cue(2.2, Outline::collapsed(), "close"),
        cue(
            3.0,
            Outline::docked(DockSize { w: 300, h: 32 }),
            "dock (hidetopbar shown)",
        ),
        cue(3.8, Outline::collapsed(), "undock"),
    ];
    (cues, 4.6)
}

fn open_home() -> (Vec<Cue>, f64) {
    // Video: khung 42 còn thu gọn, khung 43 đã mở 40%. Bắt đầu giữa hai khung.
    let start = 42.5 / 30.0;
    let cues = vec![
        Cue {
            at_s: 0.0,
            target: Outline::collapsed(),
            label: "collapsed",
        },
        Cue {
            at_s: start,
            target: Outline::expanded(View::Home),
            label: "open: home",
        },
    ];
    (cues, 62.0 / 30.0)
}

fn fmt_point(p: Point) -> String {
    format!("{:.2} {:.2}", p.x, p.y)
}

/// Conic 1/4 đường tròn (control ở góc) → cung elip SVG. Chiều quét theo hướng rẽ của start → ctrl → end.
fn svg_path(segments: &[Segment]) -> String {
    let mut d = String::new();
    let mut current = Point { x: 0.0, y: 0.0 };
    for seg in segments {
        match *seg {
            Segment::MoveTo(p) => {
                let _ = write!(d, "M{} ", fmt_point(p));
                current = p;
            }
            Segment::LineTo(p) => {
                let _ = write!(d, "L{} ", fmt_point(p));
                current = p;
            }
            Segment::ConicTo { ctrl, end, .. } => {
                let (rx, ry) = ((end.x - current.x).abs(), (end.y - current.y).abs());
                let cross = (ctrl.x - current.x) * (end.y - ctrl.y)
                    - (ctrl.y - current.y) * (end.x - ctrl.x);
                let sweep = u8::from(cross > 0.0);
                let _ = write!(d, "A{rx:.2} {ry:.2} 0 0 {sweep} {} ", fmt_point(end));
                current = end;
            }
            Segment::Close => d.push('Z'),
        }
    }
    d
}

fn svg_fill(o: &Outline) -> (String, String) {
    match shape::fill(o) {
        Fill::Solid(c) => (
            String::new(),
            format!(
                "rgba({},{},{},{})",
                c.r * 255.0,
                c.g * 255.0,
                c.b * 255.0,
                c.a
            ),
        ),
        Fill::Gradient(stops) => {
            let stops: String = stops
                .iter()
                .map(|s| {
                    let c = s.color;
                    format!(
                        r#"<stop offset="{:.4}" stop-color="rgb({:.0},{:.0},{:.0})" stop-opacity="{:.3}"/>"#,
                        s.offset,
                        c.r * 255.0,
                        c.g * 255.0,
                        c.b * 255.0,
                        c.a
                    )
                })
                .collect();
            let defs = format!(
                r#"<linearGradient id="g" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="0" y2="{:.2}">{stops}</linearGradient>"#,
                o.height
            );
            (defs, "url(#g)".to_owned())
        }
    }
}

fn frame_svg(tween: &Tween<Outline>, t_s: f64, label: &str) -> String {
    let o = tween.value();
    let (defs, fill) = svg_fill(&o);
    let mut body = format!(
        r#"<path d="{}" fill="{fill}"/>"#,
        svg_path(&shape::outline_path(&o))
    );
    if let Some((rim, alpha)) = shape::rim(&o) {
        let _ = write!(
            body,
            r#"<path d="{}" fill="none" stroke="white" stroke-opacity="{alpha:.3}"/>"#,
            svg_path(&rim)
        );
    }
    let sent_glass = if tween.is_resting() {
        shape::glass_rect(&o)
    } else {
        None
    };
    if let Some(g) = sent_glass {
        let _ = write!(
            body,
            r##"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" fill="none" stroke="#7fd4ff" stroke-dasharray="6 4"/>"##,
            g.x, g.y, g.w, g.h, g.r
        );
    }
    let state = match (tween.is_resting(), sent_glass.is_some()) {
        (false, _) => "animating",
        (true, true) => "resting, glass sent",
        (true, false) => "resting",
    };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}">
<defs><linearGradient id="bg" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="{w}" y2="{h}"><stop offset="0" stop-color="#3a6ea5"/><stop offset="0.5" stop-color="#c0587e"/><stop offset="1" stop-color="#f2a65a"/></linearGradient>{defs}</defs>
<rect width="{w}" height="{h}" fill="#3a6ea5"/><rect width="{w}" height="{h}" fill="url(#bg)"/>
{body}
<text x="16" y="{ty}" font-family="sans-serif" font-size="18" fill="white">t = {t_ms:4.0} ms   {label}   ({state})   w={ow:.1} h={oh:.1}</text>
</svg>"##,
        w = SURFACE_WIDTH,
        h = SURFACE_HEIGHT,
        ty = SURFACE_HEIGHT - 16.0,
        t_ms = t_s * 1000.0,
        ow = o.width,
        oh = o.height,
    )
}

fn render(out: &Path, fps: f64, (cues, total_s): (Vec<Cue>, f64)) -> std::io::Result<usize> {
    fs::create_dir_all(out)?;
    let dt = 1.0 / fps;
    let mut tween = Tween::settled(cues[0].target);
    let mut next_cue = 1;
    let mut label = cues[0].label;
    let frames = (total_s * fps).round() as usize;
    for i in 0..frames {
        let t_s = i as f64 * dt;
        // Cue rơi vào giữa hai khung: đổi đích tại đúng thời điểm rồi chạy phần thời gian còn lại.
        if i > 0 {
            let mut prev = t_s - dt;
            while next_cue < cues.len() && cues[next_cue].at_s <= t_s {
                let cue = &cues[next_cue];
                tween = tween.advance(cue.at_s - prev).retarget(cue.target);
                prev = cue.at_s;
                label = cue.label;
                next_cue += 1;
            }
            tween = tween.advance(t_s - prev);
        }
        fs::write(
            out.join(format!("frame-{i:04}.svg")),
            frame_svg(&tween, t_s, label),
        )?;
    }
    Ok(frames)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(out) = args.first().map(PathBuf::from) else {
        eprintln!("usage: render_demo <out-dir> [fps] [tour|open-home]");
        return ExitCode::from(2);
    };
    let fps = match args.get(1).map(|s| s.parse::<f64>()) {
        None => 60.0,
        Some(Ok(v)) if v.is_finite() && v > 0.0 => v,
        Some(_) => {
            eprintln!("fps must be a positive number");
            return ExitCode::from(2);
        }
    };
    let script = match args.get(2).map(String::as_str) {
        None | Some("tour") => tour(),
        Some("open-home") => open_home(),
        Some(other) => {
            eprintln!("unknown script {other:?}, expected tour or open-home");
            return ExitCode::from(2);
        }
    };
    match render(&out, fps, script) {
        Ok(n) => {
            println!("wrote {n} frames to {}", out.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("render failed: {e}");
            ExitCode::FAILURE
        }
    }
}
