// Vòng đời tiến trình notch (Rust): spawn qua Meta.WaylandClient để cửa sổ nhận diện được theo kết nối
// Wayland (S10), nói chuyện qua pipe JSON từng dòng (quyết định 11), respawn có giới hạn (quyết định 12).

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';

export const PROTO_VERSION = 1;
const MAX_LINE_BYTES = 64 * 1024;
const RESPAWN_DELAY_MS = 1000;
const MAX_RESPAWNS = 5;
// Chạy được lâu thế này rồi mới crash thì coi như lỗi mới, đếm lại từ đầu.
const STABLE_RUN_MS = 60_000;
const READY_TIMEOUT_MS = 5000;

export class ClientProcess {
    /**
     * @param {object} params
     * @param {string} params.path binary tuyệt đối, đã kiểm là chạy được
     * @param {() => object} params.getMonitor `{w, h, scale}` của màn hình chính cho tin `hello`
     * @param {(win: Meta.Window, client: Meta.WaylandClient) => void} params.onWindow lúc `window-created`
     * @param {() => void} params.onWindowGone tiến trình đã chết, cửa sổ sắp bị Mutter gỡ
     * @param {(msg: object) => void} params.onMessage tin hợp lệ từ stdout
     * @param {object} params.log
     */
    constructor({path, getMonitor, onWindow, onWindowGone, onMessage, log}) {
        this._path = path;
        this._getMonitor = getMonitor;
        this._onWindow = onWindow;
        this._onWindowGone = onWindowGone;
        this._onMessage = onMessage;
        this._log = log;
        this._client = null;
        this._stdin = null;
        this._startedUs = 0;
        this._respawns = 0;
        this._timeouts = new Set();
        this._readyTimeoutId = 0;
        this._isDestroyed = false;
        this._windowCreatedId = global.display.connect('window-created',
            (_display, win) => this._onWindowCreated(win));
    }

    get pid() {
        return this._client?.get_subprocess()?.get_identifier() ?? null;
    }

    start() {
        if (this._isDestroyed)
            return;
        const launcher = new Gio.SubprocessLauncher({
            flags: Gio.SubprocessFlags.STDIN_PIPE | Gio.SubprocessFlags.STDOUT_PIPE,
        });
        let client;
        try {
            client = Meta.WaylandClient.new_subprocess(global.context, launcher, [this._path]);
        } catch (e) {
            this._log.error(`spawn ${this._path} failed: ${e.message}`);
            this._scheduleRespawn();
            return;
        } finally {
            // Launcher giữ bản sao fd socket Wayland của client: không close thì khi client chết,
            // Mutter không thấy ngắt kết nối và cửa sổ vẫn được quản lý (bẫy 3 của spike).
            launcher.close();
        }
        const subprocess = client.get_subprocess();
        this._client = client;
        this._stdin = subprocess.get_stdin_pipe();
        this._startedUs = GLib.get_monotonic_time();
        this._readLines(client, subprocess.get_stdout_pipe());
        this._watchExit(client);
        this._readyTimeoutId = this._addTimeout(READY_TIMEOUT_MS, () => {
            this._readyTimeoutId = 0;
            this._log.warn(`no ready from pid ${subprocess.get_identifier()} within ${READY_TIMEOUT_MS} ms`);
        });
        this.send({t: 'hello', proto: PROTO_VERSION, monitor: this._getMonitor()});
    }

    /** Gửi một tin. Tiến trình có thể vừa chết (đang chờ respawn): khi đó chỉ ghi log. */
    send(msg) {
        if (!this._stdin)
            return false;
        try {
            this._stdin.write_all(new TextEncoder().encode(`${JSON.stringify(msg)}\n`), null);
            this._stdin.flush(null);
            return true;
        } catch (e) {
            this._log.warn(`send ${msg.t} failed: ${e.message}`);
            return false;
        }
    }

    destroy() {
        if (this._isDestroyed)
            return;
        this._isDestroyed = true;
        global.display.disconnect(this._windowCreatedId);
        this._timeouts.forEach(id => GLib.source_remove(id));
        this._timeouts.clear();
        const subprocess = this._client?.get_subprocess();
        this._client = null;
        this._stdin = null;
        subprocess?.force_exit();
    }

    _onWindowCreated(win) {
        if (this._client?.owns_window(win))
            this._onWindow(win, this._client);
    }

    _readLines(client, stream) {
        const data = new Gio.DataInputStream({base_stream: stream, close_base_stream: true});
        const readNext = () => data.read_line_async(GLib.PRIORITY_DEFAULT, null, (source, result) => {
            let line;
            try {
                [line] = source.read_line_finish_utf8(result);
            } catch (e) {
                if (!this._isDestroyed)
                    this._log.warn(`client stdout read failed: ${e.message}`);
                return;
            }
            if (line === null || this._isDestroyed || client !== this._client)
                return;
            this._onLine(line);
            readNext();
        });
        readNext();
    }

    _onLine(line) {
        if (line.length > MAX_LINE_BYTES) {
            this._log.warn(`client line too long (${line.length} bytes), ignored`);
            return;
        }
        let msg;
        try {
            msg = JSON.parse(line);
        } catch (e) {
            this._log.warn(`client sent invalid JSON (${e.message}): ${line.slice(0, 200)}`);
            return;
        }
        if (typeof msg !== 'object' || msg === null || typeof msg.t !== 'string') {
            this._log.warn(`client message without type: ${line.slice(0, 200)}`);
            return;
        }
        if (msg.t === 'ready')
            this._onReady(msg);
        this._onMessage(msg);
    }

    _onReady(msg) {
        this._clearTimeout(this._readyTimeoutId);
        this._readyTimeoutId = 0;
        const ms = Math.round((GLib.get_monotonic_time() - this._startedUs) / 1000);
        this._log.info(`client ready in ${ms} ms (pid ${this.pid}, version ${msg.version})`);
        if (msg.proto !== PROTO_VERSION)
            this._log.error(`client speaks protocol ${msg.proto}, expected ${PROTO_VERSION}`);
    }

    _watchExit(client) {
        const subprocess = client.get_subprocess();
        subprocess.wait_async(null, (proc, result) => {
            try {
                proc.wait_finish(result);
            } catch (e) {
                this._log.warn(`wait for client failed: ${e.message}`);
            }
            if (this._isDestroyed || client !== this._client)
                return;
            // get_exit_status() khi tiến trình chết vì signal gây GIO-CRITICAL (bẫy 4 của spike).
            const how = proc.get_if_exited() ? `exit ${proc.get_exit_status()}` : `signal ${proc.get_term_sig()}`;
            const livedMs = (GLib.get_monotonic_time() - this._startedUs) / 1000;
            this._log.warn(`client exited (${how}) after ${Math.round(livedMs)} ms`);
            this._client = null;
            this._stdin = null;
            this._clearTimeout(this._readyTimeoutId);
            this._readyTimeoutId = 0;
            this._onWindowGone();
            if (livedMs >= STABLE_RUN_MS)
                this._respawns = 0;
            this._scheduleRespawn();
        });
    }

    _scheduleRespawn() {
        if (this._isDestroyed)
            return;
        if (this._respawns >= MAX_RESPAWNS) {
            this._log.error(`client crashed ${MAX_RESPAWNS} times in a row, giving up until re-enabled`);
            return;
        }
        this._respawns++;
        this._addTimeout(RESPAWN_DELAY_MS, () => this.start());
    }

    _addTimeout(ms, callback) {
        const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
            this._timeouts.delete(id);
            callback();
            return GLib.SOURCE_REMOVE;
        });
        this._timeouts.add(id);
        return id;
    }

    _clearTimeout(id) {
        if (id && this._timeouts.delete(id))
            GLib.source_remove(id);
    }
}
