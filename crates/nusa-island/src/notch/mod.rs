//! Phần GTK: cửa sổ trong suốt, vẽ notch theo `Model` bằng animation, input region theo hình đích.

mod content;
mod paint;
mod stage;
mod tabbar;
mod window;

pub use content::{ContentHooks, LayerWidgets};
pub use stage::StageHooks;
pub use window::{NotchWindow, PointerHooks};
