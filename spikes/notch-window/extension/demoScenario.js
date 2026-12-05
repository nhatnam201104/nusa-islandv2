// Chụp từng màn của notch (gói nook/ của client) trên gnome-shell headless để đối chiếu với video tham khảo.
// Chạy khi có NUSA_SPIKE_OUT và NUSA_SPIKE_DEMO (run-headless.sh đặt).
//
// Mỗi màn: gửi `tab <màn>`, chờ spring ổn định, chụp vùng surface ở giữa mép trên.
// Thêm một chuỗi khung lúc mở từ thu gọn sang màn chính để đo thời gian animation.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {addTimeout} from './notch.js';

const SETTLE_MS = 900;
const SHOT = {width: 1100, height: 420};
const VIEWS = [
    'home', 'music', 'music-output', 'music-lyrics', 'music-lyrics-full',
    'calendar', 'tray', 'prompter', 'prompter-voice', 'ai', 'files',
];
// Chụp liên tiếp lúc mở để so với 12 khung (400 ms) trong video.
const OPEN_SEQUENCE_SHOTS = 8;
const OPEN_SEQUENCE_GAP_MS = 60;

Gio._promisify(Shell.Screenshot.prototype, 'screenshot_area');

export class DemoScenario {
    constructor(session, {outDir, log}) {
        this._session = session;
        this._outDir = outDir;
        this._log = log;
        this._timeouts = new Set();
        this._shots = [];
        GLib.mkdir_with_parents(outDir, 0o755);
    }

    run() {
        this._steps()
            .catch(e => this._log(`demo failed: ${e.message}\n${e.stack}`))
            .finally(() => {
                this._writeReport();
                this.destroy();
            });
    }

    destroy() {
        this._timeouts.forEach(id => GLib.source_remove(id));
        this._timeouts.clear();
    }

    async _steps() {
        await this._waitForStartup();
        await this._session.start();
        await this._sleep(SETTLE_MS);
        await this._shoot('collapsed');

        this._session.send('expand home');
        for (let i = 0; i < OPEN_SEQUENCE_SHOTS; i++) {
            await this._shoot(`open-${String(i).padStart(2, '0')}`);
            await this._sleep(OPEN_SEQUENCE_GAP_MS);
        }
        for (const view of VIEWS) {
            this._session.send(`tab ${view}`);
            await this._sleep(SETTLE_MS);
            await this._shoot(view);
        }
        this._session.send('collapse');
        await this._sleep(SETTLE_MS);
        await this._shoot('collapsed-again');
    }

    async _shoot(label) {
        const monitor = Main.layoutManager.primaryMonitor;
        const x = monitor.x + Math.round((monitor.width - SHOT.width) / 2);
        const path = GLib.build_filenamev([this._outDir, `${label}.png`]);
        const startedUs = GLib.get_monotonic_time();
        try {
            const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
            await new Shell.Screenshot().screenshot_area(x, monitor.y, SHOT.width, SHOT.height, stream);
            stream.close(null);
        } catch (e) {
            this._log(`screenshot ${label} failed: ${e.message}`);
            return;
        }
        const record = {label, path, atUs: startedUs, glass: this._session.glassRect ?? null};
        this._shots.push(record);
        this._log(JSON.stringify(record));
    }

    _writeReport() {
        const path = GLib.build_filenamev([this._outDir, 'report.json']);
        GLib.file_set_contents(path, JSON.stringify({shots: this._shots}, null, 2));
        this._log(`report written: ${path}`);
    }

    async _waitForStartup() {
        if (Main.layoutManager._startingUp) {
            await new Promise(resolve => {
                const id = Main.layoutManager.connect('startup-complete', () => {
                    Main.layoutManager.disconnect(id);
                    resolve();
                });
            });
        }
        if (Main.overview.visible)
            Main.overview.hide();
        await this._sleep(SETTLE_MS);
    }

    _sleep(ms) {
        return new Promise(resolve => addTimeout(this._timeouts, ms, resolve));
    }
}
