// Lõi của spike: spawn client notch, ghim cửa sổ của nó vào một layer riêng nằm trên top bar,
// và ẩn layer khi overview mở, khi monitor đang fullscreen, hoặc khi khoá máy.
//
// Vì sao dùng layer riêng: sync_actor_stacking của Mutter hạ mọi window actor xuống đáy
// *actor cha của nó* mỗi lần restack. Nếu cha là một layer chỉ chứa notch thì việc hạ đó vô hại,
// không cần guard trên `display::restacked`.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {GlassLayer} from './glass.js';
import {DockMode, PanelDock} from './panelDock.js';

const WINDOW_WAIT_MS = 15000;
const RESPAWN_DELAY_MS = 1000;
const TEARDOWN_FALLBACK_MS = 2000;
const MAX_RESPAWNS = 5;

export const HideReason = Object.freeze({
    OVERVIEW: 'overview',
    FULLSCREEN: 'fullscreen',
    LOCKED: 'locked',
});

export class NotchSession {
    constructor({clientPath, log}) {
        this._clientPath = clientPath;
        this._log = log;
        this._signals = [];
        this._timeouts = new Set();
        this._hideReasons = new Set();
        this._respawns = 0;
        this._isDestroyed = false;
        this.client = null;
        this.window = null;
        this.stdin = null;
        this._glassRect = null;

        this.layer = new Clutter.Actor({name: 'nusaNotchLayer'});
        const {uiGroup, panelBox} = Main.layoutManager;
        uiGroup.insert_child_above(this.layer, panelBox);
        this.glass = new GlassLayer(this.layer);
        uiGroup.insert_child_below(this.glass.layer, this.layer);
        this._keepAbovePanel();
        this._watchVisibility();
        this.dock = new PanelDock({
            layer: this.layer,
            onModeChange: (mode, size) => this._sendDockMode(mode, size),
            log,
        });
    }

    get hideReasons() {
        return [...this._hideReasons];
    }

    // Dải kính client báo gần nhất: [x, y, w, h, r] (toạ độ surface) hoặc null.
    get glassRect() {
        return this._glassRect;
    }

    async start() {
        const {client, stdin, stdout} = spawnClient(this._clientPath, ['--notch', '--glass'],
            {withStdin: true, withStdout: true});
        this.client = client;
        this.stdin = stdin;
        this._watchExit(client);
        this._readStdout(client, stdout);
        // Nhận actor vào layer ngay khi cửa sổ vừa được tạo (actor chưa map). Nếu remove_child một
        // window actor đang map, Clutter báo GLib-CRITICAL g_hash_table_iter_next (đã đo trong spike).
        this.window = await waitForWindow(client, this._timeouts, {onCreated: win => this._adopt(win)});
        this._pin();
        this.glass.setWindowActor(this.window.get_compositor_private());
        this._syncFullscreen();
        this.dock.resend();
        this._log(`notch ready pid=${client.get_subprocess().get_identifier()}`);
        return this.window;
    }

    // Client có thể vừa chết (đang chờ respawn): ghi vào pipe đã đóng sẽ ném lỗi, chỉ log lại.
    // Client mới sẽ nhận lại trạng thái qua dock.resend() trong start().
    send(command) {
        if (!this.stdin)
            return;
        try {
            this.stdin.write_all(new TextEncoder().encode(`${command}\n`), null);
            this.stdin.flush(null);
        } catch (e) {
            this._log(`send '${command}' failed: ${e.message}`);
        }
    }

    // Tắt an toàn: ẩn layer (unmap actor) → kill client → chờ Mutter tự destroy window actor
    // rồi mới destroy layer. Không bao giờ remove_child một window actor đang map.
    destroy() {
        if (this._isDestroyed)
            return;
        this._isDestroyed = true;
        this._timeouts.forEach(id => GLib.source_remove(id));
        this._timeouts.clear();
        this._signals.forEach(([obj, id]) => obj.disconnect(id));
        this._signals = [];
        this.dock.destroy();
        this.dock = null;
        this.layer.hide();
        this.glass.destroy();
        this.glass = null;

        const actor = this.window?.get_compositor_private();
        this.client?.get_subprocess()?.force_exit();
        this.client = null;
        this.window = null;
        this.stdin = null;
        teardownLayer(this.layer, actor, this._log);
    }

    // ---------- ghim ----------

    _pin() {
        const win = this.window;
        win.set_type?.(Meta.WindowType.DOCK);
        if (win.hide_from_window_list)
            win.hide_from_window_list();
        else
            this.client.hide_from_window_list(win);
        win.stick();
        win.make_above();
        this._placeOnPrimary();
    }

    _placeOnPrimary() {
        const monitor = Main.layoutManager.primaryMonitor;
        if (!this.window || !monitor)
            return;
        const rect = this.window.get_frame_rect();
        const x = monitor.x + Math.round((monitor.width - rect.width) / 2);
        this.window.move_frame(true, x, monitor.y);
    }

    _adopt(win) {
        const actor = win.get_compositor_private();
        if (!actor) {
            this._log('warning: no actor at window-created, notch stays below the top bar');
            return;
        }
        if (actor.mapped)
            this._log('warning: adopting a mapped window actor (expect GLib-CRITICAL)');
        actor.get_parent()?.remove_child(actor);
        this.layer.add_child(actor);
    }

    // hidetopbar gắn lại panelBox bằng removeChrome + addChrome, mà addChrome đưa panelBox lên đỉnh
    // uiGroup. Chỉ chèn layer một lần lúc khởi động thì thanh sẽ đè lên notch (đã gặp trên phiên thật).
    // set_child_above_sibling chỉ đổi thứ tự, không remove_child actor đang map, nên an toàn.
    _keepAbovePanel() {
        const {uiGroup, panelBox} = Main.layoutManager;
        const raise = () => {
            const children = uiGroup.get_children();
            if (children.includes(panelBox) && children.indexOf(this.layer) < children.indexOf(panelBox))
                uiGroup.set_child_above_sibling(this.layer, panelBox);
            // Kính luôn nằm ngay dưới notch (vẫn trên panelBox vì notch đã ở trên panelBox).
            const glass = this.glass?.layer;
            if (glass && uiGroup.get_children().indexOf(glass) !== uiGroup.get_children().indexOf(this.layer) - 1)
                uiGroup.set_child_below_sibling(glass, this.layer);
        };
        this._connect(uiGroup, 'child-added', raise);
        raise();
    }

    _sendDockMode(mode, size) {
        if (mode === DockMode.DOCKED)
            this.send(`dock ${size.width} ${size.height}`);
        else
            this.send('edge');
    }

    // ---------- ẩn/hiện ----------

    _watchVisibility() {
        this._connect(Main.overview, 'showing', () => this._setHidden(HideReason.OVERVIEW, true));
        this._connect(Main.overview, 'hidden', () => this._setHidden(HideReason.OVERVIEW, false));
        this._connect(global.display, 'in-fullscreen-changed', () => this._syncFullscreen());
        this._connect(Main.sessionMode, 'updated', () => this._syncLocked());
        if (Main.screenShield)
            this._connect(Main.screenShield, 'active-changed', () => this._syncLocked());
        this._connect(Main.layoutManager, 'monitors-changed', () => {
            this._placeOnPrimary();
            this._syncFullscreen();
        });
        this._setHidden(HideReason.OVERVIEW, Main.overview.visible);
        this._syncLocked();
    }

    _syncFullscreen() {
        const index = this.window?.get_monitor() ?? Main.layoutManager.primaryIndex;
        const monitor = Main.layoutManager.monitors[index];
        this._setHidden(HideReason.FULLSCREEN, Boolean(monitor?.inFullscreen));
    }

    _syncLocked() {
        const isLocked = Main.sessionMode.isLocked || Boolean(Main.screenShield?.active);
        this._setHidden(HideReason.LOCKED, isLocked);
    }

    _setHidden(reason, isHidden) {
        if (isHidden)
            this._hideReasons.add(reason);
        else
            this._hideReasons.delete(reason);
        this.layer.visible = this._hideReasons.size === 0;
    }

    // ---------- vòng đời client ----------

    _watchExit(client) {
        const subprocess = client.get_subprocess();
        subprocess.wait_async(null, () => {
            if (this._isDestroyed || client !== this.client)
                return;
            const how = subprocess.get_if_exited()
                ? `exit ${subprocess.get_exit_status()}`
                : `signal ${subprocess.get_term_sig()}`;
            this._log(`notch client exited (${how})`);
            this.window = null;
            this._setGlass(null);
            if (this._respawns >= MAX_RESPAWNS) {
                this._log('respawn limit reached, giving up');
                return;
            }
            this._respawns++;
            addTimeout(this._timeouts, RESPAWN_DELAY_MS, () => {
                this.start().catch(e => this._log(`respawn failed: ${e.message}`));
            });
        });
    }

    // Client in 'glass X Y W H R' / 'glass none' mỗi khi dải kính đổi; dòng khác chỉ ghi log.
    _readStdout(client, stream) {
        const data = new Gio.DataInputStream({base_stream: stream, close_base_stream: true});
        const readNext = () => data.read_line_async(GLib.PRIORITY_DEFAULT, null, (source, result) => {
            let line;
            try {
                [line] = source.read_line_finish_utf8(result);
            } catch (e) {
                this._log(`client stdout read failed: ${e.message}`);
                return;
            }
            if (line === null || this._isDestroyed || client !== this.client)
                return;
            this._onClientLine(line);
            readNext();
        });
        readNext();
    }

    _onClientLine(line) {
        if (!line.startsWith('glass ')) {
            this._log(`client: ${line}`);
            return;
        }
        const rest = line.slice('glass '.length).trim();
        if (rest === 'none') {
            this._setGlass(null);
            return;
        }
        const values = rest.split(/\s+/).map(Number);
        if (values.length !== 5 || !values.every(Number.isFinite) || values.some(v => v < 0)) {
            this._log(`client: bad glass line '${line}'`);
            return;
        }
        this._setGlass(values);
    }

    _setGlass(rect) {
        this._glassRect = rect;
        this.glass?.update(rect);
    }

    _connect(obj, signal, handler) {
        this._signals.push([obj, obj.connect(signal, handler)]);
    }
}

// ---------- tiện ích dùng chung ----------

export function spawnClient(clientPath, args, {withStdin = false, withStdout = false} = {}) {
    let flags = Gio.SubprocessFlags.NONE;
    if (withStdin)
        flags |= Gio.SubprocessFlags.STDIN_PIPE;
    if (withStdout)
        flags |= Gio.SubprocessFlags.STDOUT_PIPE;
    const launcher = new Gio.SubprocessLauncher({flags});
    const argv = ['python3', '-I', clientPath, ...args];
    const client = Meta.WaylandClient.new_subprocess(global.context, launcher, argv);
    // Launcher giữ bản sao fd socket Wayland của client cho tới khi close() hoặc bị GC.
    // Không close thì khi client chết, Mutter không thấy ngắt kết nối và cửa sổ vẫn được quản lý.
    launcher.close();
    const stdin = withStdin ? client.get_subprocess().get_stdin_pipe() : null;
    const stdout = withStdout ? client.get_subprocess().get_stdout_pipe() : null;
    return {client, stdin, stdout};
}

export function waitForWindow(client, timeouts, {onCreated = null} = {}) {
    return new Promise((resolve, reject) => {
        const timeoutId = addTimeout(timeouts, WINDOW_WAIT_MS, () => {
            global.display.disconnect(createdId);
            reject(new Error(`no window within ${WINDOW_WAIT_MS} ms`));
        });
        const createdId = global.display.connect('window-created', (_d, win) => {
            if (!client.owns_window(win))
                return;
            global.display.disconnect(createdId);
            onCreated?.(win);
            whenFirstFrame(win, timeouts, () => {
                clearTimeout(timeouts, timeoutId);
                resolve(win);
            });
        });
    });
}

function whenFirstFrame(win, timeouts, callback) {
    const actor = win.get_compositor_private();
    if (!actor) {
        const id = GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
            timeouts.delete(id);
            whenFirstFrame(win, timeouts, callback);
            return GLib.SOURCE_REMOVE;
        });
        timeouts.add(id);
        return;
    }
    // Không sửa cây actor ngay trong 'first-frame': Mutter đang duyệt dở dữ liệu nội bộ
    // (GLib-CRITICAL g_hash_table_iter_next). Hoãn sang lượt idle kế tiếp.
    const frameId = actor.connect('first-frame', () => {
        actor.disconnect(frameId);
        const idleId = GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
            timeouts.delete(idleId);
            callback();
            return GLib.SOURCE_REMOVE;
        });
        timeouts.add(idleId);
    });
}

// Chỉ destroy layer khi nó đã rỗng, và không bao giờ destroy ngay trong callback của Clutter.
// Destroy layer bên trong signal 'destroy' của window actor (lúc actor vẫn còn là con của layer)
// làm gnome-shell abort: clutter_actor_destroy_all_children assertion (đã đo trong spike).
function teardownLayer(layer, actor, log) {
    const destroyLater = () => GLib.idle_add(GLib.PRIORITY_DEFAULT, () => {
        layer.destroy();
        return GLib.SOURCE_REMOVE;
    });
    if (!actor || actor.get_parent() !== layer) {
        destroyLater();
        return;
    }
    let fallbackId = 0;
    const removedId = layer.connect('child-removed', (_layer, child) => {
        if (child !== actor)
            return;
        layer.disconnect(removedId);
        GLib.source_remove(fallbackId);
        destroyLater();
    });
    fallbackId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, TEARDOWN_FALLBACK_MS, () => {
        // Client không thoát kịp. Actor đang unmap (layer đã ẩn) nên trả về window_group là an toàn.
        layer.disconnect(removedId);
        log('teardown fallback: returning window actor to window_group');
        layer.remove_child(actor);
        global.window_group.add_child(actor);
        destroyLater();
        return GLib.SOURCE_REMOVE;
    });
}

export function addTimeout(timeouts, ms, callback) {
    const id = GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
        timeouts.delete(id);
        callback();
        return GLib.SOURCE_REMOVE;
    });
    timeouts.add(id);
    return id;
}

export function clearTimeout(timeouts, id) {
    if (timeouts.delete(id))
        GLib.source_remove(id);
}
