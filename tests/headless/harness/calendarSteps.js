// Kịch bản kiểm thử headless Mốc 6a (Lịch tháng, sự kiện SQLite, HomeSlot::Timer, HomeSlot::Week).
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import * as P from './probes.js';

const MOTION_MS = 400;
const DEFAULT_HOME_SLOTS = ['media', 'timer', 'mixer', 'meters', 'week'];

// Toạ độ surface 1380 × 528 @ 1,25×:
// - Home 5 ô rộng 1312 × 183: origin_x = (1380 - 1312) / 2 = 34.
// - Ô Timer bắt đầu ở dx = 34 + 281 = 315; nút "Bắt đầu"/"Tạm dừng" ở local (90, 149) -> dx = 405, dy = 149.
// - Ô Week bắt đầu ở dx = 34 + 1032 = 1066; tâm ở dx = 1206, dy = 100.
// - Màn Calendar 625 × 310: origin_x = (1380 - 625) / 2 = 377.5; nút xoá sự kiện đầu tiên ở dx = 660, dy = 132.5.
const HOME_ORIGIN_X = (1380 - 1312) / 2;
const TIMER_ORIGIN_X = HOME_ORIGIN_X + 281;
const TIMER_PRIMARY_BTN = {dx: TIMER_ORIGIN_X + 90, dy: 149};
const TIMER_RESET_BTN = {dx: TIMER_ORIGIN_X + 177.5, dy: 149};
const CAL_ORIGIN_X = (1380 - 625) / 2;
const CAL_FIRST_DELETE_BTN = {dx: CAL_ORIGIN_X + 282.5, dy: 132.5};

const VIEW_HEIGHTS = {
    home: 183,
    music: 241,
    'music-output': 464,
    'music-lyrics': 244,
    'music-lyrics-full': 244,
    calendar: 310,
    tray: 153,
    prompter: 316,
    'prompter-voice': 316,
    ai: 225,
    files: 225,
    notifications: 248,
};

const TABBAR_WIDTH = 345;
const TABBAR_GAP = 12.5;
const TABBAR_HEIGHT = 33.75;
const TABBAR_ICON_STEP = 33.125;
const TABBAR_PADDING_X = 6.25;
const TABBAR_PILL_W = 100.625;

function send(msg) {
    if (!P.session()?.notchClient?.send(msg))
        throw new Error(`could not send ${msg.t}`);
}

function tabPoint(viewName, activeView) {
    const m = P.monitor();
    const hasDemo = GLib.getenv('NUSA_DEMO') === '1';
    const barW = TABBAR_WIDTH + (hasDemo ? TABBAR_ICON_STEP : 0);
    const barLeft = 690 - barW / 2;
    const panelH = VIEW_HEIGHTS[activeView] ?? 183;
    const y = panelH + TABBAR_GAP + TABBAR_HEIGHT / 2;

    if (viewName === 'home') {
        const homeX = barLeft + TABBAR_PADDING_X + (activeView === 'home' ? TABBAR_PILL_W / 2 : TABBAR_ICON_STEP / 2);
        return {dx: homeX, dy: y, screenY: m.y + y};
    }
    // Tab "Lịch" nằm ở index 2: sau Home và Nhạc.
    const calX = barLeft + TABBAR_PADDING_X + TABBAR_PILL_W + TABBAR_ICON_STEP + TABBAR_ICON_STEP / 2;
    return {dx: calX, dy: y, screenY: m.y + y};
}

function unixMode(path) {
    const file = Gio.File.new_for_path(path);
    if (!file.query_exists(null))
        return null;
    const info = file.query_info('unix::mode', Gio.FileQueryInfoFlags.NONE, null);
    return info.get_attribute_uint32('unix::mode') & 0o777;
}

async function waitConcealed(run, timeoutMs = 4500) {
    await run.waitFor(
        () => !P.session()?.debugState?.reveal?.revealed && P.pickAt(P.PILL) !== 'notch',
        'notch to conceal',
        timeoutMs,
    );
}

async function resetToHomeAndConceal(run) {
    const session = P.session();
    if (!session)
        return;
    if (session.debugState.state.expanded && session.debugState.state.view !== 'home') {
        const pt = tabPoint('home', session.debugState.state.view);
        await run.pointer.click(P.screenPoint({dx: pt.dx, dy: pt.dy}));
        await run.waitFor(() => session.debugState.state.view === 'home', 'return to home view', 2500);
        await run.sleep(450);
    }
    if (session.debugState.state.expanded) {
        send({t: 'close', reason: 'key'});
        await run.sleep(MOTION_MS + 150);
    }
    run.moveAway();
    send({t: 'reveal', on: false, reason: 'key'});
    await waitConcealed(run, 4000);
}

export const steps = [
    async function runCalendarSteps(run) {
        const session = run.session();
        const calFeat = session?.feature?.('calendar') ?? null;
        run.check('calendarFeatureRegistered', calFeat !== null);
        if (!session || !calFeat)
            return;

        const settings = session._settings ?? null;
        const origSlots = settings?.get_strv?.('home-slots') ?? DEFAULT_HOME_SLOTS;
        const origFocusMin = settings?.get_int?.('timer-focus-minutes') ?? 25;

        try {
            run.moveAway();
            await waitConcealed(run, 4000).catch(() => {});
            settings?.set_strv?.('home-slots', DEFAULT_HOME_SLOTS);
            settings?.set_int?.('timer-focus-minutes', 25);
            await run.sleep(150);

            // 1. Tạo sự kiện cục bộ cho hôm nay qua calendar.add_event và mở Home -> kiểm tra Home 5 ô & Timer.
            const nowSec = Math.floor(Date.now() / 1000);
            send({
                t: 'calendar.add_event',
                title: 'Headless Calendar Event',
                start_ts: nowSec,
                end_ts: nowSec + 3600,
                all_day: false,
            });
            await run.sleep(250);

            send({t: 'reveal', on: true, reason: 'key'});
            await run.sleep(MOTION_MS + 100);
            send({t: 'open', reason: 'key'});
            await run.waitFor(() => session.debugState.state.expanded, 'open notch for calendar slots', 2500);
            await run.sleep(MOTION_MS + 100);
            if (session.debugState.state.view !== 'home') {
                const homeTab = tabPoint('home', session.debugState.state.view);
                await run.pointer.click(P.screenPoint({dx: homeTab.dx, dy: homeTab.dy}));
                await run.waitFor(() => session.debugState.state.view === 'home', 'switch to home for calendar slots', 2500);
                run.pointer.moveTo(...P.screenPoint(P.BODY));
                await run.sleep(MOTION_MS + 100);
            } else {
                run.pointer.moveTo(...P.screenPoint(P.BODY));
                await run.sleep(100);
            }

            // Bấm nút "Bắt đầu" trên HomeSlot::Timer (dx = 34 + 281 + 90 = 405).
            await run.pointer.click(P.screenPoint(TIMER_PRIMARY_BTN));
            await run.waitFor(
                () => calFeat.latestTimerState()?.phase === 'running',
                'timer started from HomeSlot::Timer',
                3000,
            );
            const startedState = calFeat.latestTimerState();
            run.check('calendarTimerStartsFromHomeSlot',
                startedState?.phase === 'running' && startedState?.mode === 'focus');

            // Chuyển sang tab "Lịch" (View::Calendar 625 × 310).
            const calTab = tabPoint('calendar', 'home');
            await run.pointer.click(P.screenPoint({dx: calTab.dx, dy: calTab.dy}));
            await run.waitFor(() => session.debugState.state.view === 'calendar', 'open View::Calendar', 2500);
            await run.sleep(450);

            const calProbe = await run.probe('06a-calendar');
            run.check('calendarTabOpened', calProbe?.session?.state?.view === 'calendar');

            // Xoá sự kiện cục bộ đầu tiên bằng nút × trên View::Calendar (Capture + Claimed).
            await run.pointer.click(P.screenPoint(CAL_FIRST_DELETE_BTN));
            await run.sleep(250);

            // Kiểm tra quyền file SQLite calendar.db (0o700 thư mục, 0o600 file DB & -wal/-shm).
            const dataDir = GLib.build_filenamev([GLib.get_user_data_dir(), 'nusa-island']);
            const dbPath = GLib.build_filenamev([dataDir, 'calendar.db']);
            let auxOk = true;
            for (const ext of ['-wal', '-shm']) {
                const m = unixMode(`${dbPath}${ext}`);
                if (m !== null && m !== 0o600)
                    auxOk = false;
            }
            run.check('calendarDbPermissions',
                unixMode(dataDir) === 0o700 && unixMode(dbPath) === 0o600 && auxOk);

            // Kiểm tra Lock screen nhận được calendar.timer_state đang chạy & gửi calendar.timer_cmd pause.
            const lockscreen = session.feature?.('lockscreen') ?? null;
            if (lockscreen) {
                Main.sessionMode.pushMode('unlock-dialog');
                try {
                    await run.waitFor(() => Main.sessionMode.isLocked, 'lock for timer check', 2500);
                    await run.waitFor(() => lockscreen.debugState().visible, 'lockscreen timer visible', 2500);
                    run.check('calendarLockscreenShowsRunningTimer',
                        lockscreen.timerDebugState().hasPomodoro &&
                        lockscreen.timerDebugState().phase === 'running' &&
                        lockscreen.debugState().hasTimer);

                    // Mở rộng thẻ lockscreen và bấm nút Tạm dừng -> gửi calendar.timer_cmd pause tới Rust.
                    const m = P.monitor();
                    const collapsedCx = Math.round(m.x + (m.width - 290) / 2 + 145);
                    const collapsedCy = Math.round(m.y + 21);
                    await run.pointer.click([collapsedCx, collapsedCy]);
                    await run.waitFor(() => lockscreen.debugState().mode === 'expanded', 'expand lockscreen timer', 2000);

                    const uiGroup = Main.layoutManager.uiGroup;
                    const layer = uiGroup.get_children().find(c => c.name === 'nusaLockscreenLayer') ?? null;
                    const findByName = (root, name) => {
                        if (!root)
                            return null;
                        if (root.name === name)
                            return root;
                        for (const ch of root.get_children?.() ?? []) {
                            const hit = findByName(ch, name);
                            if (hit)
                                return hit;
                        }
                        return null;
                    };
                    const toggleBtn = findByName(layer, 'nusaLockscreenTimerToggleBtn');
                    if (toggleBtn) {
                        const [bx, by] = toggleBtn.get_transformed_position();
                        const [bw, bh] = toggleBtn.get_size();
                        await run.pointer.click([Math.round(bx + bw / 2), Math.round(by + bh / 2)]);
                    }
                    await run.waitFor(
                        () => calFeat.latestTimerState()?.phase === 'paused',
                        'timer paused from lockscreen',
                        2500,
                    );
                    run.check('calendarLockscreenPauseUpdatesRustTimer',
                        calFeat.latestTimerState()?.phase === 'paused');
                } finally {
                    try {
                        Main.sessionMode.popMode('unlock-dialog');
                    } catch {
                        // Đã pop.
                    }
                    await run.waitFor(() => !Main.sessionMode.isLocked, 'unlock after calendar check', 2500)
                        .catch(() => {});
                }
            } else {
                run.check('calendarLockscreenShowsRunningTimer', false);
                run.check('calendarLockscreenPauseUpdatesRustTimer', false);
            }

            // Reset lại timer về Idle & đóng sạch, trả last_view về 'home'.
            send({t: 'calendar.timer_cmd', action: 'reset'});
            await run.waitFor(() => calFeat.latestTimerState()?.phase === 'idle', 'timer reset to idle', 2000);
            await resetToHomeAndConceal(run);
            run.check('calendarReturnedCleanToHome',
                session.debugState.state.view === 'hidden' && !session.debugState.reveal.revealed);
        } finally {
            send({t: 'calendar.timer_cmd', action: 'reset'});
            settings?.set_strv?.('home-slots', origSlots);
            settings?.set_int?.('timer-focus-minutes', origFocusMin);
            await resetToHomeAndConceal(run).catch(() => {});
        }
    },
];
