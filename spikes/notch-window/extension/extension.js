// Spike notch-window (S10 + S11 + dời đồng hồ). Code thử, không phải code sản phẩm.
//
// - Chế độ thật (mặc định): dời đồng hồ sang phải, spawn notch, ghim lên trên top bar,
//   ẩn khi overview/fullscreen/khoá máy. Click vào notch để mở rộng/thu gọn,
//   thử click xuyên phần trong suốt quanh notch.
// - Chế độ kịch bản: khi có NUSA_SPIKE_OUT (run-headless.sh đặt), chạy tự động và ghi report.json.

import GLib from 'gi://GLib';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

import {ClockMover} from './clock.js';
import {NotchSession} from './notch.js';
import {DemoScenario} from './demoScenario.js';
import {Scenario} from './scenario.js';

const TAG = '[nusa-spike]';

export default class NotchWindowSpike extends Extension {
    enable() {
        const log = message => console.log(`${TAG} ${message}`);
        const clientPath = GLib.build_filenamev([this.path, 'client.py']);
        this._clock = new ClockMover(log);
        this._clock.move();
        this._session = new NotchSession({clientPath, log});

        const outDir = GLib.getenv('NUSA_SPIKE_OUT');
        if (outDir && GLib.getenv('NUSA_SPIKE_DEMO')) {
            this._scenario = new DemoScenario(this._session, {outDir, log});
            this._scenario.run();
            return;
        }
        if (outDir) {
            this._scenario = new Scenario(this._session, {outDir, clientPath, log});
            this._scenario.run();
            return;
        }
        this._session.start().catch(e => log(`start failed: ${e.message}`));
    }

    disable() {
        this._scenario?.destroy();
        this._scenario = null;
        this._session?.destroy();
        this._session = null;
        this._clock?.restore();
        this._clock = null;
    }
}
