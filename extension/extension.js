// Nusa Island: spawn tiến trình notch (Rust) và ghim cửa sổ của nó ở giữa mép trên màn hình chính.
// Phần việc nằm ở `session.js`.

import GLib from 'gi://GLib';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

import {NotchSession} from './session.js';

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
        const settings = this.getSettings();
        const clientPath = resolveClientPath(settings.get_string('client-path'));
        if (!clientPath) {
            // Để extension ở trạng thái bật nhưng không làm gì: không spawn thứ không chạy được.
            return;
        }
        this._session = new NotchSession({
            clientPath,
            config: {
                pressureThreshold: settings.get_int('pressure-threshold'),
                pressureTimeoutMs: settings.get_int('pressure-timeout'),
                hideDelayMs: settings.get_int('hide-delay'),
                cooldownMs: settings.get_int('reveal-cooldown'),
                glass: settings.get_boolean('glass'),
                hoverExpand: settings.get_boolean('hover-expand'),
                hoverRevealDelayMs: settings.get_int('hover-reveal-delay'),
                hoverExpandDelayMs: settings.get_int('hover-expand-delay'),
            },
            settings,
            log,
        });
        this._settings = settings;
        this._settingsSignalIds = [
            settings.connect('changed::glass',
                () => this._session?.setGlassEnabled(settings.get_boolean('glass'))),
            settings.connect('changed::hover-expand',
                () => this._session?.updateConfig({hoverExpand: settings.get_boolean('hover-expand')})),
            settings.connect('changed::hover-reveal-delay',
                () => this._session?.updateConfig({hoverRevealDelayMs: settings.get_int('hover-reveal-delay')})),
            settings.connect('changed::hover-expand-delay',
                () => this._session?.updateConfig({hoverExpandDelayMs: settings.get_int('hover-expand-delay')})),
        ];
    }

    disable() {
        if (this._settings && this._settingsSignalIds) {
            for (const id of this._settingsSignalIds)
                this._settings.disconnect(id);
        }
        this._settingsSignalIds = [];
        this._settings = null;
        this._session?.destroy();
        this._session = null;
    }

    /** Cho kịch bản headless và debug. */
    get session() {
        return this._session ?? null;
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
