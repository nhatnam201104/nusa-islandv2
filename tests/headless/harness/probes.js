// Đo trạng thái notch từ phía shell: pick của Clutter, vị trí cửa sổ, actor/cửa sổ/tiến trình còn sót.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export const PRODUCT = 'nusa-island@nhatnam201104.github.io';
const LAYER_NAME = 'nusaNotchLayer';
const SLOT_NAME = 'nusaNotchSlot';
const WINDOW_TITLE = 'nusa-island-notch';

// Toạ độ trong surface 1380×528 của client (crates/nusa-island/src/metrics.rs, tỷ lệ 1,25×).
export const PILL = {dx: 690, dy: 16}; // giữa notch thu gọn 290×43 và viên nang ghép 275×h
export const BODY = {dx: 690, dy: 125}; // trong thân panel mở rộng (Home 183, Music 241), ngoài dạng thu gọn
export const OUTSIDE = {dx: 40, dy: 380}; // trong suốt ở mọi trạng thái

export function session() {
    return Main.extensionManager.lookup(PRODUCT)?.stateObj?.session ?? null;
}

export function notchWindow() {
    return session()?.notchLayer?.window ?? null;
}

export function layerActor() {
    return session()?.notchLayer?.actor ?? null;
}

export function monitor() {
    return Main.layoutManager.primaryMonitor;
}

/** Điểm trên màn hình ứng với toạ độ surface, tính cả translation của layer (ghép thanh). */
export function screenPoint({dx, dy}) {
    const rect = notchWindow()?.get_frame_rect();
    if (!rect)
        return null;
    const layer = layerActor();
    return [rect.x + dx + (layer?.translation_x ?? 0), rect.y + dy + (layer?.translation_y ?? 0)];
}

export function pickAt(point) {
    const at = screenPoint(point);
    if (!at)
        return 'no-window';
    const picked = global.stage.get_actor_at_pos(Clutter.PickMode.REACTIVE, ...at);
    if (!picked)
        return 'none';
    if (layerActor()?.contains(picked))
        return 'notch';
    return Main.layoutManager.panelBox.contains(picked) ? 'panel' : picked.constructor.name;
}

export function isPinned(win) {
    return win.get_frame_rect().y === monitor().y && win.is_on_all_workspaces() && win.skip_taskbar;
}

export function isLayerAbovePanel() {
    const {uiGroup, panelBox} = Main.layoutManager;
    const children = uiGroup.get_children();
    const layer = layerActor();
    return Boolean(layer) && children.indexOf(layer) > children.indexOf(panelBox);
}

/** Đồng hồ đang ở đâu: 'center', 'right' hoặc tên khác. */
export function clockBox() {
    const parent = Main.panel.statusArea.dateMenu?.container.get_parent();
    if (parent === Main.panel._centerBox)
        return 'center';
    return parent === Main.panel._rightBox ? 'right' : String(parent?.get_name());
}

export function leftovers(clientPath) {
    const layers = Main.layoutManager.uiGroup.get_children().filter(a => a.get_name() === LAYER_NAME).length;
    const slots = Main.panel._centerBox.get_children().filter(a => a.get_name() === SLOT_NAME).length;
    const windows = global.display.list_all_windows().filter(w => w.get_title() === WINDOW_TITLE).length;
    const processes = countProcesses(clientPath);
    return {layers, slots, windows, processes, total: layers + slots + windows + processes};
}

export function msSince(startUs) {
    return Math.round((GLib.get_monotonic_time() - startUs) / 100) / 10;
}

export function stats(values) {
    const sorted = [...values].sort((a, b) => a - b);
    return {min: sorted[0], median: sorted[Math.floor(sorted.length / 2)], max: sorted.at(-1)};
}

// Đếm tiến trình notch còn sống (đọc /proc, không phụ thuộc procps).
function countProcesses(clientPath) {
    if (!clientPath)
        return 0;
    const children = Gio.File.new_for_path('/proc')
        .enumerate_children('standard::name', Gio.FileQueryInfoFlags.NONE, null);
    let count = 0;
    let info;
    while ((info = children.next_file(null))) {
        const pid = info.get_name();
        if (!/^\d+$/.test(pid))
            continue;
        try {
            const [, cmdline] = GLib.file_get_contents(`/proc/${pid}/cmdline`);
            if (new TextDecoder().decode(cmdline).split('\0')[0] === clientPath && isAlive(pid))
                count++;
        } catch {
            // Tiến trình vừa thoát giữa chừng.
        }
    }
    children.close(null);
    return count;
}

function isAlive(pid) {
    const [, bytes] = GLib.file_get_contents(`/proc/${pid}/stat`);
    const state = new TextDecoder().decode(bytes).split(') ')[1]?.[0];
    return state !== 'Z' && state !== 'X';
}
