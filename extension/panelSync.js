// Đồng bộ hiển thị 1:1 giữa `hidetopbar@mathieu.bidon.ca` và notch (cùng trượt lên/xuống như một thanh).
// Không giữ listener hay timer khi nhàn rỗi: chỉ giữ signal trên `panelBox` trong lúc notch cần giữ thanh.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import {ExtensionState} from 'resource:///org/gnome/shell/misc/extensionUtils.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const HIDETOPBAR_UUID = 'hidetopbar@mathieu.bidon.ca';
const DEFAULT_ANIM_SEC = 0.2;
const HANDLED_WINDOW_TYPES = new Set([
    Meta.WindowType.NORMAL,
    Meta.WindowType.DOCK,
    Meta.WindowType.DIALOG,
    Meta.WindowType.MODAL_DIALOG,
    Meta.WindowType.TOOLBAR,
    Meta.WindowType.MENU,
    Meta.WindowType.UTILITY,
    Meta.WindowType.SPLASHSCREEN,
]);

export class PanelSync {
    /**
     * @param {object} params
     * @param {() => void} params.onHoldChange gọi khi `isSelfHeld` đổi để đồng bộ `reveal.panel(...)`
     * @param {object} params.log
     */
    constructor({onHoldChange, log}) {
        this._onHoldChange = onHoldChange;
        this._log = log;
        this._enabled = false;
        this._wanted = false;
        this._selfHeld = false;
        this._guarding = false;
        this._showingInProgress = false;
        this._showingLastY = -Infinity;
        this._hidingInProgress = false;
        this._unredirectDisabled = false;
        this._guardSignals = [];
        this._settings = null;
        this._extStateId = Main.extensionManager.connect('extension-state-changed', (_m, ext) => {
            if (ext.uuid === HIDETOPBAR_UUID)
                this._refreshSettings();
        });
        this._refreshSettings();
    }

    get isSelfHeld() {
        return this._selfHeld;
    }

    /**
     * Đồng bộ trạng thái giữ `panelBox` theo trạng thái hiện/mở rộng của notch.
     * @param {{enabled: boolean, visible: boolean, reveal: object}} params
     */
    sync({enabled, visible, reveal}) {
        this._enabled = Boolean(enabled);
        const wanted = Boolean(
            this._enabled &&
            visible &&
            (reveal.expanded ||
                reveal.hovered ||
                reveal.activity ||
                (reveal.revealed && (reveal.reason !== 'panel' || this._selfHeld)))
        );
        this._wanted = wanted;

        const {panelBox, primaryMonitor: monitor} = Main.layoutManager;
        if (wanted) {
            this._hidingInProgress = false;
            this._ensureGuardSignals(panelBox);
            if (!panelBox || !monitor)
                return;
            if (!panelBox.visible || panelBox.y < monitor.y) {
                const heldChanged = !this._selfHeld;
                this._selfHeld = true;
                this._setUnredirectDisabled(true);
                this._slideIn(panelBox, monitor);
                if (heldChanged)
                    this._onHoldChange();
            }
            return;
        }

        this._disconnectGuardSignals();
        this._showingInProgress = false;

        if (!this._selfHeld) {
            if (!this._hidingInProgress)
                this._setUnredirectDisabled(false);
            return;
        }

        this._selfHeld = false;
        if (
            this._enabled &&
            panelBox &&
            monitor &&
            !Main.overview.visible &&
            !this._isPointerInPanel(monitor, panelBox) &&
            !Main.panel?.menuManager?.activeMenu &&
            this._shouldAutohideNow(monitor, panelBox)
        ) {
            this._slideOut(panelBox, monitor);
        } else {
            this._setUnredirectDisabled(false);
            this._onHoldChange();
        }
    }

    destroy() {
        if (this._extStateId) {
            Main.extensionManager.disconnect(this._extStateId);
            this._extStateId = 0;
        }
        this._disconnectGuardSignals();
        this._showingInProgress = false;
        this._hidingInProgress = false;
        this._wanted = false;
        this._selfHeld = false;
        this._enabled = false;
        this._settings = null;
        this._setUnredirectDisabled(false);
    }

    _slideIn(panelBox, monitor) {
        if (this._showingInProgress)
            return;
        const duration = this._animMs();
        const startOffset = panelBox.height > 0 ? Math.max(2, Math.ceil(panelBox.height * 0.03)) : 0;
        const hiddenStartY = monitor.y - panelBox.height + startOffset;
        this._guarding = true;
        try {
            panelBox.remove_all_transitions();
            if (!panelBox.visible && panelBox.height > 0 && (panelBox.y >= monitor.y || panelBox.y < hiddenStartY))
                panelBox.y = hiddenStartY;
            panelBox.show();
        } finally {
            this._guarding = false;
        }
        const startY = panelBox.y;
        if (panelBox.y >= monitor.y || duration <= 0) {
            this._guarding = true;
            try {
                panelBox.y = monitor.y;
            } finally {
                this._guarding = false;
            }
            return;
        }
        this._showingInProgress = true;
        this._showingLastY = startY;
        panelBox.ease({
            y: monitor.y,
            duration,
            mode: Clutter.AnimationMode.EASE_OUT_QUAD,
            onComplete: () => {
                this._showingInProgress = false;
                this._showingLastY = -Infinity;
            },
        });
    }

    _slideOut(panelBox, monitor) {
        this._hidingInProgress = true;
        const duration = this._animMs();
        const targetY = monitor.y - panelBox.height;
        panelBox.remove_all_transitions();
        const finish = () => {
            if (!this._hidingInProgress)
                return;
            this._hidingInProgress = false;
            if (this._enabled && !this._wanted && !this._keepRoundCorners())
                panelBox.hide();
            this._setUnredirectDisabled(false);
        };
        if (duration <= 0) {
            panelBox.y = targetY;
            finish();
            return;
        }
        panelBox.ease({
            y: targetY,
            duration,
            mode: Clutter.AnimationMode.EASE_OUT_QUAD,
            onComplete: finish,
        });
    }

    _ensureGuardSignals(panelBox) {
        if (!panelBox || this._guardSignals.length > 0)
            return;
        this._guardSignals = ['notify::y', 'notify::visible'].map(sig => [
            panelBox,
            panelBox.connect(sig, () => this._onPanelBoxChanged()),
        ]);
    }

    _disconnectGuardSignals() {
        for (const [obj, id] of this._guardSignals)
            obj.disconnect(id);
        this._guardSignals = [];
    }

    _onPanelBoxChanged() {
        if (this._guarding || !this._wanted || !this._enabled)
            return;
        const {panelBox, primaryMonitor: monitor} = Main.layoutManager;
        if (!panelBox || !monitor)
            return;

        if (this._showingInProgress) {
            if (panelBox.visible && panelBox.y >= this._showingLastY - 0.5) {
                this._showingLastY = panelBox.y;
                return;
            }
            this._showingInProgress = false;
            this._showingLastY = -Infinity;
        }

        if (!panelBox.visible || panelBox.y < monitor.y) {
            this._guarding = true;
            try {
                panelBox.remove_all_transitions();
                panelBox.show();
                panelBox.y = monitor.y;
            } finally {
                this._guarding = false;
            }
            this._setUnredirectDisabled(true);
            if (!this._selfHeld) {
                this._selfHeld = true;
                this._onHoldChange();
            }
        }
    }

    _setUnredirectDisabled(disabled) {
        const next = Boolean(disabled);
        if (next === this._unredirectDisabled)
            return;
        this._unredirectDisabled = next;
        if (typeof global?.compositor?.disable_unredirect === 'function') {
            if (next)
                global.compositor.disable_unredirect();
            else
                global.compositor.enable_unredirect();
        } else if (typeof Meta?.disable_unredirect_for_display === 'function') {
            if (next)
                Meta.disable_unredirect_for_display(global.display);
            else
                Meta.enable_unredirect_for_display(global.display);
        }
    }

    _isPointerInPanel(monitor, panelBox) {
        if (typeof global?.get_pointer !== 'function')
            return false;
        const [px, py] = global.get_pointer();
        return px >= monitor.x &&
            px < monitor.x + monitor.width &&
            py >= monitor.y &&
            py < monitor.y + panelBox.height;
    }

    _shouldAutohideNow(monitor, panelBox) {
        if (!this._enableIntellihide())
            return true;
        const primaryIndex = Main.layoutManager.primaryIndex;
        const activeWs = global.workspace_manager.get_active_workspace_index();
        const boxX1 = monitor.x;
        const boxY1 = monitor.y;
        const boxX2 = monitor.x + monitor.width;
        const boxY2 = monitor.y + panelBox.height;
        const actors = global.get_window_actors();
        const tracker = Shell.WindowTracker.get_default();
        let topApp = null;
        for (let i = actors.length - 1; i >= 0; i--) {
            const w = actors[i].get_meta_window?.();
            if (w && isHandledWindow(w) && w.get_monitor() === primaryIndex) {
                topApp = tracker.get_window_app(w);
                break;
            }
        }
        const focusApp = tracker.focus_app || topApp;
        const focusWindow = global.display.get_focus_window();
        const filterActive = this._enableActiveWindow();

        for (const wa of actors) {
            const w = wa.get_meta_window?.();
            if (!w || !isHandledWindow(w))
                continue;
            if (w.get_workspace()?.index() !== activeWs || !w.showing_on_its_workspace())
                continue;
            if (filterActive && focusApp) {
                const app = tracker.get_window_app(w);
                const halfTiledPair = Boolean(
                    focusWindow &&
                    focusWindow.maximized_vertically &&
                    !focusWindow.maximized_horizontally &&
                    w.maximized_vertically &&
                    !w.maximized_horizontally &&
                    w.get_monitor() === focusWindow.get_monitor()
                );
                if (
                    app !== focusApp &&
                    app !== topApp &&
                    !halfTiledPair &&
                    !w.is_above() &&
                    w.get_wm_class() !== 'DropDownTerminalWindow'
                )
                    continue;
            }
            const r = w.get_frame_rect();
            if (r.x < boxX2 && r.x + r.width > boxX1 && r.y < boxY2 && r.y + r.height > boxY1)
                return true;
        }
        return false;
    }

    _refreshSettings() {
        this._settings = null;
        const ext = Main.extensionManager.lookup(HIDETOPBAR_UUID);
        if (ext?.state !== ExtensionState.ACTIVE)
            return;
        try {
            this._settings = loadHidetopbarSettings(ext);
        } catch (e) {
            this._log.debug?.(`hidetopbar settings unavailable: ${e.message}`);
            this._settings = null;
        }
    }

    _animMs() {
        const sec = this._settings?.get_double('animation-time-autohide') ?? DEFAULT_ANIM_SEC;
        return Number.isFinite(sec) && sec >= 0 ? Math.round(sec * 1000) : Math.round(DEFAULT_ANIM_SEC * 1000);
    }

    _enableIntellihide() {
        return this._settings ? this._settings.get_boolean('enable-intellihide') : true;
    }

    _enableActiveWindow() {
        return this._settings ? this._settings.get_boolean('enable-active-window') : true;
    }

    _keepRoundCorners() {
        return this._settings ? this._settings.get_boolean('keep-round-corners') : false;
    }
}

function isHandledWindow(win) {
    const wmApp = win.get_gtk_application_id?.();
    if ((wmApp === 'com.rastersoft.ding' || wmApp === 'com.desktop.ding') && win.is_skip_taskbar())
        return false;
    if (win.get_wm_class?.() === 'DropDownTerminalWindow')
        return true;
    return HANDLED_WINDOW_TYPES.has(win.get_window_type());
}

function loadHidetopbarSettings(ext) {
    const id = ext.metadata['settings-schema'] ?? `org.gnome.shell.extensions.${ext.uuid}`;
    const dir = ext.dir.get_child('schemas');
    const source = Gio.SettingsSchemaSource.new_from_directory(
        dir.get_path(), Gio.SettingsSchemaSource.get_default(), false);
    const schema = source.lookup(id, true);
    if (!schema)
        throw new Error(`schema ${id} not found in ${dir.get_path()}`);
    return new Gio.Settings({settings_schema: schema});
}
