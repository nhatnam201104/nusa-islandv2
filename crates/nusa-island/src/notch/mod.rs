//! Phần GTK: cửa sổ trong suốt, vẽ notch theo `Model` bằng animation, input region theo hình đích.

mod paint;
mod stage;
mod window;

pub use stage::StageHooks;
pub use window::{NotchWindow, PointerHooks};
