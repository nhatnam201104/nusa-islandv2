// Feature `lockscreen` phía extension (Mốc 5):
// - Hiện widget St gọn (290 × 43) hoặc mở rộng (456 × 196) ở giữa mép trên màn hình khoá.
// - Chỉ sử dụng tin `media.state` chuyển tiếp từ featureRouter và gửi `media.control`.
// Thuần JS ở top-level (không static import `gi://` hay `resource:///`) để chạy thẳng với `node --test`.

export const PREFIX = 'lockscreen';
export const WATCHES = ['media'];

export const COLLAPSED_SIZE = {w: 290, h: 43};
export const EXPANDED_SIZE = {w: 456, h: 196};

const DEFAULT_ART_ICON = 'audio-x-generic-symbolic';
const PROGRESS_TICK_MS = 1000;
const FALLBACK_TRACK_WIDTH = EXPANDED_SIZE.w - 32;

const COLLAPSED_CARD_STYLE = [
    'background-color: rgba(14, 14, 18, 0.94)',
    'border: 1px solid rgba(255, 255, 255, 0.14)',
    'border-radius: 14px',
    'color: #ffffff',
    'padding: 0 10px',
].join('; ') + ';';

const EXPANDED_CARD_STYLE = [
    'background-color: rgba(14, 14, 18, 0.94)',
    'border: 1px solid rgba(255, 255, 255, 0.14)',
    'border-radius: 24px',
    'color: #ffffff',
    'padding: 14px 16px',
    'spacing: 10px',
].join('; ') + ';';

/**
 * Chuẩn hoá tin `media.state` sang trạng thái dùng cho widget màn hình khoá.
 * Trả `null` nếu không có player hoặc player đang `'stopped'`.
 *
 * @param {object|null|undefined} msg
 * @returns {object|null}
 */
export function normalizeMediaState(msg) {
    if (!msg || typeof msg !== 'object' || msg.t !== 'media.state' || !msg.player || msg.status === 'stopped')
        return null;

    return {
        player: msg.player,
        status: msg.status === 'playing' ? 'playing' : 'paused',
        title: msg.title || 'Không rõ tên bài',
        artist: msg.artist || '',
        album: msg.album || '',
        art: typeof msg.art === 'string' && msg.art.length > 0 ? msg.art : null,
        lengthMs: Number.isFinite(msg.length_ms) && msg.length_ms > 0 ? Math.round(msg.length_ms) : null,
        positionMs: Number.isFinite(msg.position_ms) && msg.position_ms >= 0 ? Math.round(msg.position_ms) : 0,
        atMs: Number.isFinite(msg.at_ms) ? msg.at_ms : 0,
        rate: Number.isFinite(msg.rate) && msg.rate > 0 ? msg.rate : 1.0,
        can: {
            play: Boolean(msg.can?.play),
            pause: Boolean(msg.can?.pause),
            next: Boolean(msg.can?.next),
            prev: Boolean(msg.can?.prev),
            seek: Boolean(msg.can?.seek),
            shuffle: Boolean(msg.can?.shuffle),
        },
        shuffle: Boolean(msg.shuffle),
    };
}

/**
 * Ngoại suy vị trí phát hiện tại (ms) theo đồng hồ monotonic `nowMs`.
 *
 * @param {object|null|undefined} media
 * @param {number} nowMs
 * @returns {number}
 */
export function extrapolatePositionMs(media, nowMs) {
    if (!media)
        return 0;

    let pos = Number.isFinite(media.positionMs) ? media.positionMs : 0;
    if (media.status === 'playing') {
        const atMs = Number.isFinite(media.atMs) ? media.atMs : 0;
        const now = Number.isFinite(nowMs) ? nowMs : atMs;
        const rate = Number.isFinite(media.rate) && media.rate > 0 ? media.rate : 1.0;
        pos += Math.max(0, now - atMs) * rate;
    }

    const rounded = Math.max(0, Math.round(pos));
    if (typeof media.lengthMs === 'number' && media.lengthMs > 0)
        return Math.min(media.lengthMs, rounded);
    return rounded;
}

/**
 * Định dạng thời lượng (ms) thành `h:mm:ss` hoặc `m:ss`.
 *
 * @param {number} ms
 * @returns {string}
 */
export function formatDurationMs(ms) {
    const safeMs = typeof ms === 'number' && Number.isFinite(ms) && ms >= 0 ? ms : 0;
    const totalSec = Math.floor(safeMs / 1000);
    const h = Math.floor(totalSec / 3600);
    const m = Math.floor((totalSec % 3600) / 60);
    const s = totalSec % 60;
    const ss = String(s).padStart(2, '0');
    if (h > 0)
        return `${h}:${String(m).padStart(2, '0')}:${ss}`;
    return `${m}:${ss}`;
}

/**
 * Tính trạng thái hiển thị, kích thước và timer cho widget màn hình khoá.
 *
 * @param {{isLocked?: boolean, enabled?: boolean, controlsEnabled?: boolean, media?: object|null, expanded?: boolean}} [params]
 * @returns {{visible: boolean, mode: 'hidden'|'collapsed'|'expanded', width: number, height: number, shouldTickProgress: boolean, showControls: boolean}}
 */
export function computeLockViewState({
    isLocked = false,
    enabled = true,
    controlsEnabled = true,
    media = null,
    expanded = false,
} = {}) {
    const visible = Boolean(isLocked) && Boolean(enabled) && media !== null;
    const mode = !visible ? 'hidden' : (expanded ? 'expanded' : 'collapsed');
    const size = !visible ? {w: 0, h: 0} : (expanded ? EXPANDED_SIZE : COLLAPSED_SIZE);
    const shouldTickProgress = visible && expanded && media.status === 'playing';
    const showControls = visible && expanded && Boolean(controlsEnabled);
    return {
        visible,
        mode,
        width: size.w,
        height: size.h,
        shouldTickProgress,
        showControls,
    };
}

/**
 * Tính toạ độ đặt layer căn giữa mép trên của `monitor`.
 *
 * @param {{x?: number, y?: number, width?: number}|null|undefined} monitor
 * @param {number} width
 * @returns {{x: number, y: number}}
 */
export function computeTopCenterPosition(monitor, width) {
    if (!monitor)
        return {x: 0, y: 0};
    const mx = Number.isFinite(monitor.x) ? monitor.x : 0;
    const my = Number.isFinite(monitor.y) ? monitor.y : 0;
    const mw = Number.isFinite(monitor.width) ? monitor.width : 0;
    const w = Number.isFinite(width) ? width : 0;
    return {
        x: Math.round(mx + (mw - w) / 2),
        y: my,
    };
}

function applyCoverArt(iconWidget, artPath, {Gio, GLib}) {
    if (!iconWidget)
        return;

    let file = null;
    if (typeof artPath === 'string' && artPath.length > 0) {
        const isRegular = GLib?.file_test && GLib?.FileTest?.IS_REGULAR !== undefined
            ? GLib.file_test(artPath, GLib.FileTest.IS_REGULAR)
            : null;
        if (isRegular === true || isRegular === null) {
            const candidate = Gio?.File?.new_for_path?.(artPath) ?? null;
            if (candidate && (isRegular === true || candidate.query_exists?.(null)))
                file = candidate;
        }
    }

    if (file && Gio?.FileIcon) {
        iconWidget.icon_name = null;
        iconWidget.gicon = new Gio.FileIcon({file});
    } else {
        iconWidget.gicon = null;
        iconWidget.icon_name = DEFAULT_ART_ICON;
    }
}

function setEllipsizeEnd(label, Pango) {
    const ct = label?.clutter_text;
    if (!ct)
        return;
    ct.ellipsize = Pango?.EllipsizeMode?.END ?? 3;
}

/**
 * Khởi tạo feature `lockscreen` phía extension.
 * Khi `shell === null`, nạp động `gi://` và GNOME Shell; khi truyền `shell` (test), chạy đồng bộ.
 *
 * @param {{send?: (msg: object) => void, log?: object|null, settings?: object|null, shell?: object|null}} [ctx]
 * @returns {{onMessage(msg: object): void, onClientReady(): void, debugState(): object, destroy(): void}}
 */
export function create({send = () => {}, log = null, settings = null, shell = null} = {}) {
    let destroyed = false;
    let enabled = settings?.get_boolean?.('lockscreen-enabled') ?? true;
    let controlsEnabled = settings?.get_boolean?.('lockscreen-controls') ?? true;
    let media = null;
    let expanded = false;
    let timerId = 0;

    let Main = null;
    let Clutter = null;
    let Gio = null;
    let GLib = null;
    let Pango = null;
    let St = null;
    let uiGroup = null;

    let layer = null;
    let collapsedCard = null;
    let collapsedArt = null;
    let collapsedTitle = null;
    let collapsedStateLabel = null;

    let expandedCard = null;
    let expandedArt = null;
    let expandedTitle = null;
    let expandedArtist = null;
    let collapseBtn = null;
    let track = null;
    let fill = null;
    let elapsedLabel = null;
    let remainingLabel = null;
    let prevBtn = null;
    let playPauseBtn = null;
    let playPauseIcon = null;
    let nextBtn = null;

    const signals = [];

    function trackSignal(obj, signal, handler) {
        if (!obj || typeof obj.connect !== 'function')
            return;
        const id = obj.connect(signal, handler);
        if (id !== undefined && id !== null)
            signals.push([obj, id]);
    }

    function disconnectAllSignals() {
        while (signals.length > 0) {
            const [obj, id] = signals.pop();
            try {
                obj?.disconnect?.(id);
            } catch {
                // Đối tượng hoặc actor có thể đã bị shell giải phóng trước.
            }
        }
    }

    function readIsLocked() {
        if (destroyed || !Main)
            return false;
        return Boolean(Main?.sessionMode?.isLocked || Main?.screenShield?.locked);
    }

    function getNowMs() {
        if (GLib?.get_monotonic_time)
            return GLib.get_monotonic_time() / 1000;
        return Date.now();
    }

    function stopTimer() {
        if (timerId !== 0) {
            GLib?.source_remove?.(timerId);
            timerId = 0;
        }
    }

    function startTimer() {
        if (destroyed || timerId !== 0 || !GLib?.timeout_add)
            return;
        const priority = GLib.PRIORITY_DEFAULT ?? 0;
        timerId = GLib.timeout_add(priority, PROGRESS_TICK_MS, () => {
            if (destroyed) {
                timerId = 0;
                return GLib.SOURCE_REMOVE ?? false;
            }
            const viewState = computeLockViewState({
                isLocked: readIsLocked(),
                enabled,
                controlsEnabled,
                media,
                expanded,
            });
            if (!viewState.shouldTickProgress) {
                timerId = 0;
                return GLib.SOURCE_REMOVE ?? false;
            }
            updateProgress(getNowMs());
            return GLib.SOURCE_CONTINUE ?? true;
        });
    }

    function findTopTarget(children) {
        const candidates = [
            Main?.layoutManager?.screenShieldGroup ?? null,
            Main?.layoutManager?.panelBox ?? null,
        ].filter(Boolean);
        let topTarget = null;
        let topIndex = -1;
        for (const candidate of candidates) {
            const idx = children.indexOf(candidate);
            if (idx > topIndex) {
                topIndex = idx;
                topTarget = candidate;
            }
        }
        return {topTarget, topIndex};
    }

    function ensureAboveScreenShield() {
        if (destroyed || !uiGroup || !layer)
            return;
        const children = uiGroup.get_children?.() ?? [];
        const layerIndex = children.indexOf(layer);
        if (layerIndex < 0)
            return;
        const {topTarget, topIndex} = findTopTarget(children);
        if (topTarget && layerIndex < topIndex)
            uiGroup.set_child_above_sibling?.(layer, topTarget);
    }

    function updateProgress(nowMs) {
        if (!media || !elapsedLabel || !remainingLabel || !fill)
            return;
        const pos = extrapolatePositionMs(media, nowMs);
        elapsedLabel.text = formatDurationMs(pos);

        if (media.lengthMs !== null && media.lengthMs > 0) {
            const remaining = Math.max(0, media.lengthMs - pos);
            remainingLabel.text = `-${formatDurationMs(remaining)}`;
            const measuredWidth = track?.get_width?.() ?? 0;
            const trackWidth = measuredWidth > 0 ? measuredWidth : FALLBACK_TRACK_WIDTH;
            const ratio = Math.min(1, Math.max(0, pos / media.lengthMs));
            const fillW = Math.round(ratio * trackWidth);
            fill.width = fillW;
            fill.visible = fillW > 0;
        } else {
            remainingLabel.text = '';
            fill.width = 0;
            fill.visible = false;
        }
    }

    function setControlButtonState(btn, isAllowed) {
        if (!btn)
            return;
        const active = Boolean(isAllowed);
        btn.reactive = active;
        btn.can_focus = active;
        btn.opacity = active ? 255 : 90;
    }

    function dispatchControl(action, canFlag) {
        if (destroyed || !controlsEnabled || !media || !canFlag)
            return;
        send({t: 'media.control', action});
    }

    function syncView() {
        if (destroyed)
            return;

        const isLocked = readIsLocked();
        if (!isLocked || !enabled || media === null)
            expanded = false;

        const viewState = computeLockViewState({
            isLocked,
            enabled,
            controlsEnabled,
            media,
            expanded,
        });

        const monitor = Main?.layoutManager?.primaryMonitor ?? null;
        if (!viewState.visible || !monitor) {
            stopTimer();
            if (layer)
                layer.visible = false;
            if (collapsedCard)
                collapsedCard.visible = false;
            if (expandedCard)
                expandedCard.visible = false;
            return;
        }

        if (!layer)
            return;

        ensureAboveScreenShield();

        const pos = computeTopCenterPosition(monitor, viewState.width);
        layer.set_position?.(pos.x, pos.y);
        layer.set_size?.(viewState.width, viewState.height);

        if (viewState.mode === 'collapsed') {
            applyCoverArt(collapsedArt, media.art, {Gio, GLib});
            if (collapsedTitle)
                collapsedTitle.text = media.title;
            if (collapsedStateLabel)
                collapsedStateLabel.text = media.status === 'playing' ? '▶' : '⏸';
            if (collapsedCard)
                collapsedCard.visible = true;
            if (expandedCard)
                expandedCard.visible = false;
        } else {
            applyCoverArt(expandedArt, media.art, {Gio, GLib});
            if (expandedTitle)
                expandedTitle.text = media.title;
            if (expandedArtist)
                expandedArtist.text = media.artist;
            if (playPauseIcon) {
                playPauseIcon.icon_name = media.status === 'playing'
                    ? 'media-playback-pause-symbolic'
                    : 'media-playback-start-symbolic';
            }

            const canPlayPause = media.status === 'playing' ? media.can.pause : media.can.play;
            setControlButtonState(prevBtn, controlsEnabled && media.can.prev);
            setControlButtonState(playPauseBtn, controlsEnabled && canPlayPause);
            setControlButtonState(nextBtn, controlsEnabled && media.can.next);

            updateProgress(getNowMs());
            if (collapsedCard)
                collapsedCard.visible = false;
            if (expandedCard)
                expandedCard.visible = true;
        }

        layer.visible = true;

        if (viewState.shouldTickProgress)
            startTimer();
        else
            stopTimer();
    }

    function buildUi() {
        const horizOrientation = Clutter?.Orientation?.HORIZONTAL ?? 0;
        const vertOrientation = Clutter?.Orientation?.VERTICAL ?? 1;
        const alignCenter = Clutter?.ActorAlign?.CENTER ?? 2;
        const alignStart = Clutter?.ActorAlign?.START ?? 1;
        const alignEnd = Clutter?.ActorAlign?.END ?? 3;

        layer = new St.Widget({
            name: 'nusaLockscreenLayer',
            visible: false,
            reactive: false,
            layout_manager: new Clutter.BinLayout(),
        });

        // Thẻ thu gọn (290 × 43 px)
        collapsedArt = new St.Icon({
            icon_size: 27,
            icon_name: DEFAULT_ART_ICON,
            fallback_icon_name: DEFAULT_ART_ICON,
            style: 'width: 27px; height: 27px; border-radius: 6px;',
        });
        collapsedTitle = new St.Label({
            text: '',
            x_expand: true,
            y_align: alignCenter,
            style: 'font-size: 13px; font-weight: 600; color: #ffffff;',
        });
        setEllipsizeEnd(collapsedTitle, Pango);

        collapsedStateLabel = new St.Label({
            text: '⏸',
            y_align: alignCenter,
            style: 'font-size: 12px; color: rgba(255, 255, 255, 0.85);',
        });

        const collapsedRow = new St.BoxLayout({
            orientation: horizOrientation,
            x_expand: true,
            y_expand: true,
            y_align: alignCenter,
            style: 'spacing: 10px;',
        });
        collapsedRow.add_child(collapsedArt);
        collapsedRow.add_child(collapsedTitle);
        collapsedRow.add_child(collapsedStateLabel);

        collapsedCard = new St.Button({
            name: 'nusaLockscreenCollapsed',
            visible: false,
            reactive: true,
            can_focus: true,
            width: COLLAPSED_SIZE.w,
            height: COLLAPSED_SIZE.h,
            style: COLLAPSED_CARD_STYLE,
            child: collapsedRow,
        });
        trackSignal(collapsedCard, 'clicked', () => {
            if (destroyed || !media)
                return;
            expanded = true;
            syncView();
        });

        // Thẻ mở rộng (456 × 196 px)
        expandedArt = new St.Icon({
            icon_size: 68,
            icon_name: DEFAULT_ART_ICON,
            fallback_icon_name: DEFAULT_ART_ICON,
            style: 'width: 68px; height: 68px; border-radius: 12px;',
        });
        expandedTitle = new St.Label({
            text: '',
            x_expand: true,
            style: 'font-size: 15px; font-weight: 700; color: #ffffff;',
        });
        setEllipsizeEnd(expandedTitle, Pango);

        expandedArtist = new St.Label({
            text: '',
            x_expand: true,
            style: 'font-size: 13px; color: rgba(255, 255, 255, 0.72);',
        });
        setEllipsizeEnd(expandedArtist, Pango);

        const infoCol = new St.BoxLayout({
            orientation: vertOrientation,
            x_expand: true,
            y_align: alignCenter,
            style: 'spacing: 4px;',
        });
        infoCol.add_child(expandedTitle);
        infoCol.add_child(expandedArtist);

        collapseBtn = new St.Button({
            name: 'nusaLockscreenCollapseBtn',
            label: '▴',
            reactive: true,
            can_focus: true,
            y_align: alignStart,
            style: 'width: 28px; height: 28px; border-radius: 14px; background-color: rgba(255, 255, 255, 0.10); color: #ffffff; font-size: 14px;',
        });
        trackSignal(collapseBtn, 'clicked', () => {
            if (destroyed)
                return;
            expanded = false;
            syncView();
        });

        const headerRow = new St.BoxLayout({
            orientation: horizOrientation,
            x_expand: true,
            style: 'spacing: 12px;',
        });
        headerRow.add_child(expandedArt);
        headerRow.add_child(infoCol);
        headerRow.add_child(collapseBtn);

        const trackBg = new St.Widget({
            x_expand: true,
            y_align: alignCenter,
            height: 6,
            style: 'background-color: rgba(255, 255, 255, 0.20); border-radius: 3px;',
        });
        fill = new St.Widget({
            visible: false,
            x_align: alignStart,
            y_align: alignCenter,
            width: 0,
            height: 6,
            style: 'background-color: #ffffff; border-radius: 3px;',
        });
        track = new St.Widget({
            name: 'nusaLockscreenTrack',
            reactive: true,
            x_expand: true,
            height: 12,
            layout_manager: new Clutter.BinLayout(),
        });
        track.add_child(trackBg);
        track.add_child(fill);

        trackSignal(track, 'notify::width', () => {
            if (!destroyed && media && expanded)
                updateProgress(getNowMs());
        });
        trackSignal(track, 'button-press-event', (_actor, event) => {
            if (destroyed || !controlsEnabled || !media || !media.can.seek || !(media.lengthMs > 0))
                return Clutter?.EVENT_PROPAGATE ?? false;
            const button = event?.get_button?.() ?? 1;
            if (button !== 1)
                return Clutter?.EVENT_PROPAGATE ?? false;
            const coords = event?.get_coords?.();
            if (!Array.isArray(coords) || coords.length < 2)
                return Clutter?.EVENT_PROPAGATE ?? false;
            const [stageX, stageY] = coords;
            const res = track.transform_stage_point?.(stageX, stageY);
            if (!Array.isArray(res) || !res[0])
                return Clutter?.EVENT_PROPAGATE ?? false;
            const localX = res[1];
            const trackWidth = track.get_width?.() ?? 0;
            if (!(trackWidth > 0))
                return Clutter?.EVENT_PROPAGATE ?? false;
            const ratio = Math.min(1, Math.max(0, localX / trackWidth));
            const ms = Math.round(ratio * media.lengthMs);
            send({t: 'media.control', action: 'seek', ms});
            return Clutter?.EVENT_STOP ?? true;
        });

        elapsedLabel = new St.Label({
            text: '0:00',
            x_expand: true,
            x_align: alignStart,
            style: 'font-size: 11px; color: rgba(255, 255, 255, 0.72);',
        });
        remainingLabel = new St.Label({
            text: '',
            x_align: alignEnd,
            style: 'font-size: 11px; color: rgba(255, 255, 255, 0.72);',
        });

        const timeRow = new St.BoxLayout({
            orientation: horizOrientation,
            x_expand: true,
        });
        timeRow.add_child(elapsedLabel);
        timeRow.add_child(remainingLabel);

        const progressBox = new St.BoxLayout({
            orientation: vertOrientation,
            x_expand: true,
            style: 'spacing: 4px;',
        });
        progressBox.add_child(track);
        progressBox.add_child(timeRow);

        const prevIcon = new St.Icon({
            icon_name: 'media-seek-backward-symbolic',
            icon_size: 18,
        });
        prevBtn = new St.Button({
            name: 'nusaLockscreenPrevBtn',
            reactive: true,
            can_focus: true,
            style: 'width: 34px; height: 34px; border-radius: 17px; background-color: rgba(255, 255, 255, 0.12); color: #ffffff;',
            child: prevIcon,
        });
        trackSignal(prevBtn, 'clicked', () => dispatchControl('prev', media?.can?.prev));

        playPauseIcon = new St.Icon({
            icon_name: 'media-playback-start-symbolic',
            icon_size: 20,
        });
        playPauseBtn = new St.Button({
            name: 'nusaLockscreenPlayPauseBtn',
            reactive: true,
            can_focus: true,
            style: 'width: 38px; height: 38px; border-radius: 19px; background-color: rgba(255, 255, 255, 0.22); color: #ffffff;',
            child: playPauseIcon,
        });
        trackSignal(playPauseBtn, 'clicked', () => {
            const canToggle = media?.status === 'playing' ? media?.can?.pause : media?.can?.play;
            dispatchControl('play_pause', canToggle);
        });

        const nextIcon = new St.Icon({
            icon_name: 'media-seek-forward-symbolic',
            icon_size: 18,
        });
        nextBtn = new St.Button({
            name: 'nusaLockscreenNextBtn',
            reactive: true,
            can_focus: true,
            style: 'width: 34px; height: 34px; border-radius: 17px; background-color: rgba(255, 255, 255, 0.12); color: #ffffff;',
            child: nextIcon,
        });
        trackSignal(nextBtn, 'clicked', () => dispatchControl('next', media?.can?.next));

        const controlsRow = new St.BoxLayout({
            orientation: horizOrientation,
            x_expand: true,
            x_align: alignCenter,
            style: 'spacing: 24px;',
        });
        controlsRow.add_child(prevBtn);
        controlsRow.add_child(playPauseBtn);
        controlsRow.add_child(nextBtn);

        expandedCard = new St.BoxLayout({
            name: 'nusaLockscreenExpanded',
            visible: false,
            reactive: true,
            orientation: vertOrientation,
            width: EXPANDED_SIZE.w,
            height: EXPANDED_SIZE.h,
            style: EXPANDED_CARD_STYLE,
        });
        expandedCard.add_child(headerRow);
        expandedCard.add_child(progressBox);
        expandedCard.add_child(controlsRow);

        layer.add_child(collapsedCard);
        layer.add_child(expandedCard);

        uiGroup = Main?.layoutManager?.uiGroup ?? null;
        if (uiGroup) {
            const children = uiGroup.get_children?.() ?? [];
            const {topTarget} = findTopTarget(children);
            if (topTarget && typeof uiGroup.insert_child_above === 'function')
                uiGroup.insert_child_above(layer, topTarget);
            else
                uiGroup.add_child?.(layer);

            trackSignal(uiGroup, 'child-added', () => ensureAboveScreenShield());
        }
    }

    function setup(env) {
        if (destroyed)
            return;

        Main = env.Main ?? env;
        Clutter = env.Clutter ?? null;
        Gio = env.Gio ?? null;
        GLib = env.GLib ?? null;
        Pango = env.Pango ?? null;
        St = env.St ?? null;

        enabled = settings?.get_boolean?.('lockscreen-enabled') ?? true;
        controlsEnabled = settings?.get_boolean?.('lockscreen-controls') ?? true;

        trackSignal(settings, 'changed::lockscreen-enabled', () => {
            enabled = settings?.get_boolean?.('lockscreen-enabled') ?? true;
            syncView();
        });
        trackSignal(settings, 'changed::lockscreen-controls', () => {
            controlsEnabled = settings?.get_boolean?.('lockscreen-controls') ?? true;
            syncView();
        });

        trackSignal(Main?.sessionMode, 'updated', () => {
            if (!readIsLocked())
                expanded = false;
            syncView();
        });
        if (Main?.screenShield) {
            trackSignal(Main.screenShield, 'active-changed', () => {
                if (!readIsLocked())
                    expanded = false;
                syncView();
            });
        }
        trackSignal(Main?.layoutManager, 'monitors-changed', () => syncView());

        if (St && Clutter)
            buildUi();

        syncView();
    }

    async function initAsync() {
        const [clutterMod, gioMod, glibMod, pangoMod, stMod, mainMod] = await Promise.all([
            import('gi://Clutter'),
            import('gi://Gio'),
            import('gi://GLib'),
            import('gi://Pango'),
            import('gi://St'),
            import('resource:///org/gnome/shell/ui/main.js'),
        ]);
        if (destroyed)
            return;
        setup({
            Clutter: clutterMod.default ?? clutterMod,
            Gio: gioMod.default ?? gioMod,
            GLib: glibMod.default ?? glibMod,
            Pango: pangoMod.default ?? pangoMod,
            St: stMod.default ?? stMod,
            Main: mainMod,
        });
    }

    if (shell !== null) {
        setup(shell);
    } else {
        initAsync().catch(e => {
            log?.debug?.(`lockscreen init skipped: ${e?.message ?? e}`);
        });
    }

    return {
        onMessage(msg) {
            if (destroyed || !msg || typeof msg !== 'object' || msg.t !== 'media.state')
                return;
            media = normalizeMediaState(msg);
            syncView();
            const state = computeLockViewState({
                isLocked: readIsLocked(),
                enabled,
                controlsEnabled,
                media,
                expanded,
            });
            log?.debug?.(`media_state player=${media !== null} status=${media?.status ?? 'none'} mode=${state.mode}`);
        },

        onClientReady() {
            if (destroyed)
                return;
            media = null;
            expanded = false;
            stopTimer();
            if (layer)
                layer.visible = false;
            if (collapsedCard)
                collapsedCard.visible = false;
            if (expandedCard)
                expandedCard.visible = false;
        },

        debugState() {
            const isLocked = readIsLocked();
            const viewState = destroyed
                ? {visible: false, mode: 'hidden', width: 0, height: 0}
                : computeLockViewState({
                    isLocked,
                    enabled,
                    controlsEnabled,
                    media,
                    expanded,
                });
            const hasMonitor = !destroyed && Boolean(Main?.layoutManager?.primaryMonitor);
            const visible = destroyed
                ? false
                : (layer ? Boolean(layer.visible) : (viewState.visible && hasMonitor));
            const mode = visible ? viewState.mode : 'hidden';
            return {
                visible,
                mode,
                hasTimer: timerId !== 0,
                hasMedia: media !== null,
                isLocked,
                expanded: !destroyed && expanded,
                width: visible ? viewState.width : 0,
                height: visible ? viewState.height : 0,
            };
        },

        destroy() {
            destroyed = true;
            stopTimer();
            disconnectAllSignals();

            if (layer) {
                try {
                    layer.get_parent?.()?.remove_child?.(layer);
                    layer.destroy?.();
                } catch {
                    // Actor có thể đã bị huỷ trước bởi shell.
                }
            }

            layer = null;
            collapsedCard = null;
            collapsedArt = null;
            collapsedTitle = null;
            collapsedStateLabel = null;
            expandedCard = null;
            expandedArt = null;
            expandedTitle = null;
            expandedArtist = null;
            collapseBtn = null;
            track = null;
            fill = null;
            elapsedLabel = null;
            remainingLabel = null;
            prevBtn = null;
            playPauseBtn = null;
            playPauseIcon = null;
            nextBtn = null;

            uiGroup = null;
            Main = null;
            Clutter = null;
            Gio = null;
            GLib = null;
            Pango = null;
            St = null;

            media = null;
            expanded = false;
        },
    };
}
