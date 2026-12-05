// Nusa Island: spawn tiến trình notch (Rust), ghim cửa sổ của nó lên trên top bar ở giữa mép trên
// màn hình chính. Mốc 1 / T4: vòng đời tiến trình + ghim. Ẩn/hiện, đồng hồ, ghép thanh: T5. Kính: T6.

import GLib from 'gi://GLib';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {ClientProcess} from './clientProcess.js';
import {NotchLayer} from './notchLayer.js';

const TAG = '[nusa-island]';
const DEFAULT_CLIENT_PATH = ['.local', 'libexec', 'nusa-island', 'nusa-island'];

const log = {
    debug: message => console.debug(`${TAG} ${message}`),
    info: message => console.log(`${TAG} ${message}`),
    warn: message => console.warn(`${TAG} ${message}`),
    error: message => console.error(`${TAG} ${message}`),
};

export default class NusaIslandExtension extends Extension {
    enable() {
        const path = resolveClientPath(this.getSettings().get_string('client-path'));
        if (!path) {
            // Để extension ở trạng thái bật nhưng không làm gì: không spawn thứ không chạy được.
            return;
        }
        this._lastGlass = null;
        this._layer = new NotchLayer({log});
        this._client = new ClientProcess({
            path,
            getMonitor: primaryMonitorInfo,
            onWindow: (win, client) => this._layer.adopt(win, client),
            onWindowGone: () => this._layer.forget(),
            onMessage: msg => this._onMessage(msg),
            log,
        });
        this._client.start();
    }

    disable() {
        // Thứ tự bắt buộc: ẩn layer (unmap) trước khi kill tiến trình.
        this._layer?.destroy();
        this._layer = null;
        this._client?.destroy();
        this._client = null;
        this._lastGlass = null;
    }

    /** Cho kịch bản headless và debug. */
    get notchClient() {
        return this._client ?? null;
    }

    /** Cho kịch bản headless và debug. */
    get notchLayer() {
        return this._layer ?? null;
    }

    /** Dải kính client báo gần nhất `[x, y, w, h, r]` hoặc null. Lớp blur dùng ở T6. */
    get lastGlass() {
        return this._lastGlass ?? null;
    }

    _onMessage(msg) {
        switch (msg.t) {
        case 'ready':
            break;
        case 'state':
            log.debug(`state expanded=${msg.expanded} view=${msg.view}`);
            break;
        case 'glass':
            this._lastGlass = isGlassRect(msg.rect) ? msg.rect : null;
            if (msg.rect !== null && this._lastGlass === null)
                log.warn(`invalid glass rect ${JSON.stringify(msg.rect)}`);
            break;
        case 'activity':
            break;
        case 'log':
            (log[msg.level] ?? log.info)(`client: ${msg.msg}`);
            break;
        default:
            log.warn(`unknown message type '${msg.t}'`);
        }
    }
}

function resolveClientPath(configured) {
    const path = configured === ''
        ? GLib.build_filenamev([GLib.get_home_dir(), ...DEFAULT_CLIENT_PATH])
        : configured;
    if (!GLib.path_is_absolute(path)) {
        log.error(`client-path must be absolute, got '${path}'`);
        return null;
    }
    if (!GLib.file_test(path, GLib.FileTest.IS_EXECUTABLE) || GLib.file_test(path, GLib.FileTest.IS_DIR)) {
        log.error(`notch binary not found or not executable: ${path}`);
        return null;
    }
    return path;
}

function primaryMonitorInfo() {
    const {primaryIndex, primaryMonitor} = Main.layoutManager;
    return {
        w: primaryMonitor.width,
        h: primaryMonitor.height,
        scale: global.display.get_monitor_scale(primaryIndex),
    };
}

function isGlassRect(rect) {
    return Array.isArray(rect) && rect.length === 5 && rect.every(v => Number.isFinite(v) && v >= 0);
}
