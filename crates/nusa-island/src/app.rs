//! Điều phối: đọc tin từ stdin trên main loop GLib, cập nhật `Model`, gửi tin ra stdout,
//! đồng bộ cửa sổ. Stdin đóng (extension chết) hoặc stdout gãy thì thoát, không để tiến trình mồ côi.

use std::cell::{Cell, OnceCell, RefCell};
use std::io::Write;
use std::os::fd::AsFd;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use gtk::prelude::*;
use gtk::{gio, glib, graphene, gsk};

use crate::feature::host::{Host, HostPorts};
use crate::feature::{HomeSlot, ViewTarget};
use crate::layout::{HomeLayout, Layer};
use crate::metrics::View;
use crate::model::{Mode, Model};
use crate::notch::{ContentHooks, HomeView, LayerWidgets, NotchWindow, PointerHooks, StageHooks};
use crate::protocol::{self, Inbound, Outbound};
use crate::tabs::TabBar;

const APP_ID: &str = "io.github.nhatnam201104.NusaIsland";
/// Chuột rời panel mở rộng bao lâu thì thu gọn (spike, khớp video).
const COLLAPSE_AFTER_LEAVE: Duration = Duration::from_millis(400);
/// Chỉ dùng khi phát triển: chụp cửa sổ ra PNG mỗi lần animation dừng hẳn.
const SNAPSHOT_DIR_ENV: &str = "NUSA_SNAPSHOT_DIR";
/// Cùng `NUSA_SNAPSHOT_DIR`: `1` thì chụp cả từng khung đang chuyển động (kiểm nội dung không lòi
/// ra ngoài viền, và đếm khung lúc đứng yên).
const SNAPSHOT_FRAMES_ENV: &str = "NUSA_SNAPSHOT_FRAMES";

pub fn run() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id(APP_ID)
        // Extension có thể spawn lại khi bản cũ chưa thoát hẳn: không gộp vào instance cũ qua D-Bus.
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(activate);
    // Không chuyển argv cho GTK: tham số do extension quản lý, GTK không được từ chối chúng.
    app.run_with_args::<&str>(&[])
}

struct Controller {
    app: gtk::Application,
    model: Cell<Model>,
    window: OnceCell<NotchWindow>,
    host: OnceCell<Host>,
    home: OnceCell<HomeView>,
    owner_slots: OnceCell<[Option<gtk::Widget>; HomeSlot::COUNT]>,
    is_home_active: Cell<bool>,
    is_dragging_home: Cell<bool>,
    #[cfg(debug_assertions)]
    demo_filled_mask: Cell<u8>,
    leave_timer: RefCell<Option<glib::SourceId>>,
    /// Hẹn giờ duy nhất cho hạn gần nhất của bảng activity. Không có loại ngắn thì không có.
    activity_timer: RefCell<Option<glib::SourceId>>,
    snapshots: Option<Snapshots>,
}

struct Snapshots {
    dir: PathBuf,
    count: Cell<u32>,
    has_frames: bool,
}

fn activate(app: &gtk::Application) {
    let snapshots = std::env::var_os(SNAPSHOT_DIR_ENV).map(|dir| Snapshots {
        dir: PathBuf::from(dir),
        count: Cell::new(0),
        has_frames: std::env::var_os(SNAPSHOT_FRAMES_ENV).is_some_and(|v| v == "1"),
    });
    let ctl = Rc::new(Controller {
        app: app.clone(),
        model: Cell::new(Model::new()),
        window: OnceCell::new(),
        host: OnceCell::new(),
        home: OnceCell::new(),
        owner_slots: OnceCell::new(),
        is_home_active: Cell::new(false),
        is_dragging_home: Cell::new(false),
        #[cfg(debug_assertions)]
        demo_filled_mask: Cell::new(0),
        leave_timer: RefCell::new(None),
        activity_timer: RefCell::new(None),
        snapshots,
    });
    let features = build_features(&ctl);
    let host = Host::new(features, host_ports(&ctl));
    let tabs = TabBar::new(&host.owned_views());
    let collapsed_widths = host.collapsed_widths();
    let owned_home_slots = host.owned_home_slots();
    ctl.model.set(
        Model::new()
            .with_tabs(tabs)
            .with_collapsed_widths(collapsed_widths)
            .with_available_home_slots(&owned_home_slots),
    );
    if ctl.host.set(host).is_err() {
        unreachable!("host is set once in activate");
    }
    let window = NotchWindow::new(
        app,
        tabs,
        collapsed_widths,
        stage_hooks(&ctl),
        content_hooks(&ctl),
        pointer_hooks(&ctl),
    );
    window.present();
    if ctl.window.set(window).is_err() {
        unreachable!("window is set once in activate");
    }
    // Tác vụ đọc stdin giữ Controller sống tới khi stdin đóng. Hook của cửa sổ chỉ giữ Weak
    // để không tạo vòng tham chiếu window → hook → controller → window.
    spawn_stdin_reader(ctl);
}

fn stage_hooks(ctl: &Rc<Controller>) -> StageHooks {
    let (send, rest, frame) = (Rc::downgrade(ctl), Rc::downgrade(ctl), Rc::downgrade(ctl));
    StageHooks {
        on_send: Box::new(move |msg| with(&send, |c| c.send(&msg))),
        on_rest: Box::new(move || with(&rest, |c| c.snapshot_later())),
        on_frame: Box::new(move || with(&frame, |c| c.snapshot_frame_later())),
    }
}

/// Nội dung của notch do feature dựng, qua host. Màn home do khung dựng gồm 5 ô có chủ (T7).
fn content_hooks(ctl: &Rc<Controller>) -> ContentHooks {
    let (build, active) = (Rc::downgrade(ctl), Rc::downgrade(ctl));
    ContentHooks {
        build: Box::new(move |layer| {
            let ctl = build.upgrade()?;
            let host = ctl.host.get()?;
            match layer {
                Layer::View(View::Home) => Some(LayerWidgets::View(ctl.ensure_home().widget())),
                Layer::View(view) => host.build_view(view).map(LayerWidgets::View),
                Layer::Collapsed(id) => host
                    .build_collapsed_bar(id)
                    .map(LayerWidgets::CollapsedBar)
                    .or_else(|| host.build_collapsed(id).map(LayerWidgets::Collapsed)),
            }
        }),
        on_active: Box::new(move |layer, on| {
            with(&active, |c| match layer {
                Layer::View(View::Home) => c.set_home_layer_active(on),
                Layer::View(view) => c.with_host(|h| {
                    if let Some(owner) = h.owner_of_view(view) {
                        h.set_active(owner, ViewTarget::View(view), on);
                    }
                }),
                Layer::Collapsed(id) => c.with_host(|h| h.set_active(id, ViewTarget::Collapsed, on)),
            })
        }),
    }
}

fn build_features(ctl: &Rc<Controller>) -> Vec<Rc<dyn crate::feature::Feature>> {
    #[cfg(debug_assertions)]
    {
        let fill = Rc::downgrade(ctl);
        crate::feature::registry_with_demo(Rc::new(move |slot, on| {
            with(&fill, |c| c.set_demo_home_slot(slot, on));
        }))
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = ctl;
        crate::feature::registry()
    }
}

fn pointer_hooks(ctl: &Rc<Controller>) -> PointerHooks {
    let (click, enter, leave, motion, step_tab) = (
        Rc::downgrade(ctl),
        Rc::downgrade(ctl),
        Rc::downgrade(ctl),
        Rc::downgrade(ctl),
        Rc::downgrade(ctl),
    );
    PointerHooks {
        on_click: Box::new(move |x, y| with(&click, |c| c.dispatch(|m| m.click_at(x, y)))),
        on_enter: Box::new(move || {
            with(&enter, |c| {
                c.cancel_leave_timer();
                c.dispatch(|m| m.pointer(true));
            })
        }),
        on_leave: Box::new(move || {
            with(&leave, |c| {
                c.dispatch(|m| m.pointer(false));
                c.start_leave_timer(Rc::downgrade(c));
            })
        }),
        on_motion: Box::new(move |x, y| {
            motion.upgrade().is_some_and(|c| {
                let m = c.model.get();
                if m.mode() != Mode::Hidden
                    && !m.is_hovered()
                    && m.input_rects()
                        .iter()
                        .any(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
                {
                    c.cancel_leave_timer();
                    c.dispatch(|m| m.pointer(true));
                }
                c.model.get().is_clickable_at(x, y)
            })
        }),
        on_step_tab: Box::new(move |dir| with(&step_tab, |c| c.dispatch(|m| m.step_tab(dir)))),
    }
}

/// Cổng của feature, qua host. Chỉ giữ Weak, như hook của cửa sổ.
fn host_ports(ctl: &Rc<Controller>) -> HostPorts {
    let (send, log, activity, select) = (
        Rc::downgrade(ctl),
        Rc::downgrade(ctl),
        Rc::downgrade(ctl),
        Rc::downgrade(ctl),
    );
    HostPorts {
        send: Rc::new(move |msg| {
            with(&send, |c| {
                c.write_line(&protocol::encode_feature_line(&msg))
            })
        }),
        log: Rc::new(move |level, msg| with(&log, |c| c.send(&Outbound::Log { level, msg }))),
        activity: Rc::new(move |id, update| {
            with(&activity, |c| {
                c.dispatch(|m| m.activity(id, update, now_ms()));
                c.schedule_activity_timer(Rc::downgrade(c));
            })
        }),
        select: Rc::new(move |view| with(&select, |c| c.dispatch(|m| m.select(view)))),
    }
}

fn with(ctl: &Weak<Controller>, f: impl FnOnce(&Rc<Controller>)) {
    if let Some(ctl) = ctl.upgrade() {
        f(&ctl);
    }
}

impl Controller {
    fn window(&self) -> Option<&NotchWindow> {
        self.window.get()
    }

    fn dispatch(self: &Rc<Self>, step: impl FnOnce(Model) -> (Model, Vec<Outbound>)) {
        let prev_layout = self.model.get().home_layout();
        let (model, out) = step(self.model.get());
        self.model.set(model);
        for msg in &out {
            self.send(msg);
        }
        if model.home_layout() != prev_layout {
            self.sync_home_after_layout_change(model.home_layout());
        }
        if let Some(window) = self.window() {
            window.apply(&model, self.content_layer(&model));
        }
    }

    fn sync_home_after_layout_change(&self, layout: HomeLayout) {
        if let Some(home) = self.home.get() {
            home.apply_layout(layout);
        }
        if self.is_home_active.get() {
            let active = layout.active_slots();
            self.with_host(|h| h.sync_home_active(true, &active));
        }
    }

    fn set_home_layer_active(&self, on: bool) {
        self.is_home_active.set(on);
        if !on && let Some(home) = self.home.get() {
            home.reset_edit_mode();
        }
        let active = self.model.get().home_layout().active_slots();
        self.with_host(|h| h.sync_home_active(on, &active));
    }

    fn set_home_dragging(self: &Rc<Self>, dragging: bool) {
        self.is_dragging_home.set(dragging);
        if dragging {
            self.cancel_leave_timer();
        } else if !self.model.get().is_hovered() {
            self.start_leave_timer(Rc::downgrade(self));
        }
    }

    fn content_layer(&self, model: &Model) -> Option<Layer> {
        let host = self.host.get();
        model.content_layer(now_ms(), |id| host.is_some_and(|h| h.has_collapsed(id)))
    }

    fn with_host(&self, f: impl FnOnce(&Host)) {
        if let Some(host) = self.host.get() {
            f(host);
        }
    }

    fn ensure_home(self: &Rc<Self>) -> &HomeView {
        self.home.get_or_init(|| {
            let (weak_layout, weak_drag) = (Rc::downgrade(self), Rc::downgrade(self));
            let on_layout_change: Rc<dyn Fn(HomeLayout)> = Rc::new(move |next| {
                with(&weak_layout, |c| {
                    c.dispatch(|m| m.set_home_layout_from_user(next));
                });
            });
            let on_drag_active: Rc<dyn Fn(bool)> = Rc::new(move |dragging| {
                with(&weak_drag, |c| c.set_home_dragging(dragging));
            });
            let home = HomeView::new(
                self.model.get().home_layout(),
                on_layout_change,
                on_drag_active,
            );
            let owners = std::array::from_fn(|i| {
                let slot = HomeSlot::ALL[i];
                let widget = self.host.get().and_then(|h| h.build_home_slot(slot));
                if let Some(ref w) = widget {
                    home.set_slot(slot, Some(w.clone()));
                }
                widget
            });
            let _ = self.owner_slots.set(owners);
            home
        })
    }

    #[cfg(debug_assertions)]
    fn available_home_slots_with_demo(&self) -> Vec<HomeSlot> {
        let mask = self.demo_filled_mask.get();
        HomeSlot::ALL
            .into_iter()
            .filter(|&slot| {
                self.host
                    .get()
                    .is_some_and(|h| h.owner_of_slot(slot).is_some())
                    || (mask & (1 << slot.index())) != 0
            })
            .collect()
    }

    #[cfg(debug_assertions)]
    fn set_demo_home_slot(self: &Rc<Self>, slot: HomeSlot, on: bool) {
        let bit = 1u8 << slot.index();
        let next_mask = if on {
            self.demo_filled_mask.get() | bit
        } else {
            self.demo_filled_mask.get() & !bit
        };
        self.demo_filled_mask.set(next_mask);

        let home = self.ensure_home();
        if on {
            home.set_slot(slot, Some(crate::feature::demo::view::slot_block(slot)));
        } else {
            let owner = self
                .owner_slots
                .get()
                .and_then(|arr| arr[slot.index()].clone());
            home.set_slot(slot, owner);
        }
        let available = self.available_home_slots_with_demo();
        self.dispatch(|m| (m.with_available_home_slots(&available), Vec::new()));
    }

    fn send(&self, msg: &Outbound) {
        self.write_line(&protocol::encode_line(msg));
    }

    fn write_line(&self, line: &str) {
        let mut stdout = std::io::stdout().lock();
        let written = stdout.write_all(line.as_bytes());
        if let Err(e) = written.and_then(|()| stdout.flush()) {
            eprintln!("nusa-island: stdout closed ({e}), quitting");
            self.app.quit();
        }
    }

    fn start_leave_timer(&self, weak: Weak<Controller>) {
        self.cancel_leave_timer();
        if self.is_dragging_home.get() || !matches!(self.model.get().mode(), Mode::Expanded(_)) {
            return;
        }
        let id = glib::timeout_add_local_once(COLLAPSE_AFTER_LEAVE, move || {
            with(&weak, |c| {
                // Timer đã chạy: chỉ quên id, gỡ lại sẽ lỗi.
                c.leave_timer.take();
                c.dispatch(Model::collapse_after_leave);
            });
        });
        self.leave_timer.replace(Some(id));
    }

    fn cancel_leave_timer(&self) {
        if let Some(id) = self.leave_timer.take() {
            id.remove();
        }
    }

    fn handle_line(self: &Rc<Self>, line: &str) {
        let msg = match protocol::parse_line(line) {
            Ok(msg) => msg,
            Err(e) => {
                eprintln!("nusa-island: ignoring line: {e}");
                return;
            }
        };
        match msg {
            Inbound::Feature(ref feature_msg) => self.with_host(|h| h.dispatch(feature_msg)),
            // `ready` đi trước, rồi feature mới bắt đầu (và có thể gửi tin ngay).
            Inbound::Hello { .. } => {
                self.dispatch(|m| m.handle(&msg));
                self.with_host(Host::start);
            }
            Inbound::Visible { on } => {
                self.dispatch(|m| m.handle(&msg));
                self.with_host(|h| h.set_visible(on));
            }
            _ => self.dispatch(|m| m.handle(&msg)),
        }
    }

    /// Hẹn lại timer tới hạn gần nhất của bảng activity (nền chung T3).
    fn schedule_activity_timer(&self, weak: Weak<Controller>) {
        if let Some(id) = self.activity_timer.take() {
            id.remove();
        }
        let Some(deadline) = self.model.get().activity_deadline() else {
            return;
        };
        let delay = Duration::from_millis(deadline.saturating_sub(now_ms()));
        let id = glib::timeout_add_local_once(delay, move || {
            with(&weak, |c| {
                // Timer đã chạy: chỉ quên id, gỡ lại sẽ lỗi.
                c.activity_timer.take();
                c.dispatch(|m| m.expire_activity(now_ms()));
                c.schedule_activity_timer(Rc::downgrade(c));
            });
        });
        self.activity_timer.replace(Some(id));
    }

    /// Chụp ở lượt idle sau, khi khung cuối đã được vẽ.
    fn snapshot_later(self: &Rc<Self>) {
        if self.snapshots.is_none() {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || with(&weak, |c| c.save_snapshot()));
    }

    /// Chụp khung chuyển động này sau khi nó được vẽ (chỉ với `NUSA_SNAPSHOT_FRAMES=1`).
    fn snapshot_frame_later(self: &Rc<Self>) {
        if !self.snapshots.as_ref().is_some_and(|s| s.has_frames) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::idle_add_local_once(move || with(&weak, |c| c.save_snapshot_as(true)));
    }

    fn save_snapshot(&self) {
        self.save_snapshot_as(false);
    }

    fn save_snapshot_as(&self, is_frame: bool) {
        let (Some(shots), Some(window)) = (&self.snapshots, self.window()) else {
            return;
        };
        let n = shots.count.get() + 1;
        shots.count.set(n);
        let mode = self.model.get().mode().name();
        // Ảnh lúc dừng giữ tên cũ (`001-collapsed.png`) cho các kịch bản đã có.
        let name = if is_frame {
            format!("{n:03}-frame-{mode}.png")
        } else {
            format!("{n:03}-{mode}.png")
        };
        let path = shots.dir.join(name);
        match render_to_png(window.window(), &path) {
            Ok(()) => eprintln!("nusa-island: snapshot {}", path.display()),
            Err(e) => eprintln!("nusa-island: snapshot {} failed: {e}", path.display()),
        }
    }
}

/// Đồng hồ monotonic tính bằng ms, cho bảng activity.
fn now_ms() -> u64 {
    u64::try_from(glib::monotonic_time() / 1000).unwrap_or(0)
}

fn spawn_stdin_reader(ctl: Rc<Controller>) {
    let fd = match std::io::stdin().as_fd().try_clone_to_owned() {
        Ok(fd) => fd,
        Err(e) => {
            eprintln!("nusa-island: cannot read stdin: {e}");
            ctl.app.quit();
            return;
        }
    };
    let lines = gio::DataInputStream::new(&gio_unix::InputStream::take_fd(fd));
    glib::spawn_future_local(async move {
        loop {
            match lines.read_line_utf8_future(glib::Priority::DEFAULT).await {
                Ok(Some(line)) => ctl.handle_line(&line),
                Ok(None) => {
                    eprintln!("nusa-island: stdin closed, quitting");
                    break;
                }
                Err(e) => {
                    eprintln!("nusa-island: stdin read failed ({e}), quitting");
                    break;
                }
            }
        }
        ctl.app.quit();
    });
}

/// Vẽ lại cửa sổ (gồm cả nền CSS của theme, nếu còn) ra PNG có kênh alpha.
fn render_to_png(window: &gtk::ApplicationWindow, path: &Path) -> Result<(), String> {
    let (w, h) = (window.width(), window.height());
    let paintable = gtk::WidgetPaintable::new(Some(window));
    let snapshot = gtk::Snapshot::new();
    paintable.snapshot(&snapshot, f64::from(w), f64::from(h));
    // Không có node nào nghĩa là cửa sổ hoàn toàn trong suốt (ẩn hẳn, không nền theme).
    let node = snapshot
        .to_node()
        .ok_or("window draws nothing (fully transparent)")?;
    let renderer = gsk::CairoRenderer::new();
    renderer
        .realize_for_display(&WidgetExt::display(window))
        .map_err(|e| e.to_string())?;
    let viewport = graphene::Rect::new(0.0, 0.0, w as f32, h as f32);
    let texture = renderer.render_texture(&node, Some(&viewport));
    renderer.unrealize();
    texture.save_to_png(path).map_err(|e| e.to_string())
}
