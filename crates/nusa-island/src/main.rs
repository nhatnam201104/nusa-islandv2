//! Tiến trình notch, do extension spawn qua `Meta.WaylandClient` (quyết định 6, 12).
//! Giao tiếp qua stdin/stdout, mỗi dòng một JSON (quyết định 11).

fn main() -> gtk::glib::ExitCode {
    nusa_island::app::run()
}
