// Kịch bản kiểm thử headless Mốc 6b (Khay tệp kéo-thả — View::Tray).
// Kiểm tra:
// - Đăng ký feature `tray`, nhận `tray.add_uris` -> `tray.status { count: 2 }`
// - Mở notch & bấm tab "Khay" (index 3) xác nhận `view === 'tray'` & `stats().itemCount === 2`
// - Kiểm quyền & bền vững `tray.db` (0o700/0o600) qua `kill -9`
// - Đóng notch rồi giả lập `_setDndActiveForTest` mở thẳng vào `view === 'tray'`
// - Gọi `tray.clear` dọn sạch, trả `last_view` về `'home'` và `waitConcealed`.

import GdkPixbuf from 'gi://GdkPixbuf';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import * as P from './probes.js';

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
    demo: 275,
};

const TAB_INDEX = {
    home: 0,
    music: 1,
    'music-output': 1,
    'music-lyrics': 1,
    'music-lyrics-full': 1,
    calendar: 2,
    tray: 3,
    prompter: 4,
    'prompter-voice': 4,
    ai: 5,
    files: 6,
    notifications: 7,
    demo: 8,
};

const TABBAR_WIDTH = 345;
const TABBAR_GAP = 12.5;
const TABBAR_HEIGHT = 33.75;
const TABBAR_ICON_STEP = 33.125;
const TABBAR_PADDING_X = 6.25;

function primaryMonitorRect() {
    const m = Main.layoutManager.primaryMonitor;
    return {x: m.x, y: m.y, width: m.width, height: m.height};
}

function tabPoint(run, activeView, targetIndex) {
    const m = primaryMonitorRect();
    const hasDemo = GLib.getenv('NUSA_DEMO') === '1';
    const tabCount = 8 + (hasDemo ? 1 : 0);
    const barW = TABBAR_WIDTH + (hasDemo ? TABBAR_ICON_STEP : 0);
    const pillW = barW - 2 * TABBAR_PADDING_X - (tabCount - 1) * TABBAR_ICON_STEP;
    const activeIdx = TAB_INDEX[activeView] ?? 0;

    let localX = TABBAR_PADDING_X;
    let targetCenterLocalX = TABBAR_PADDING_X + pillW / 2;
    for (let i = 0; i < tabCount; i++) {
        const w = i === activeIdx ? pillW : TABBAR_ICON_STEP;
        if (i === targetIndex) {
            targetCenterLocalX = localX + w / 2;
            break;
        }
        localX += w;
    }

    const panelH = VIEW_HEIGHTS[activeView] ?? 183;
    return {
        x: run.centerX() - barW / 2 + targetCenterLocalX,
        y: m.y + panelH + TABBAR_GAP + TABBAR_HEIGHT / 2,
    };
}

async function pointerClick(run, x, y) {
    await run.pointer.click([Math.round(x), Math.round(y)]);
}

function unixMode(path) {
    const file = Gio.File.new_for_path(path);
    if (!file.query_exists(null))
        return null;
    const info = file.query_info('unix::mode', Gio.FileQueryInfoFlags.NONE, null);
    return info.get_attribute_uint32('unix::mode') & 0o777;
}

async function waitConcealed(run, timeoutMs = 5000) {
    await run.waitFor(
        () => {
            const s = run.session()?.debugState;
            return s && !s.reveal?.revealed && !s.state?.expanded && P.pickAt(P.PILL) !== 'notch';
        },
        'notch to conceal',
        timeoutMs,
    );
}

export const steps = [
    async run => {
        const session = run.session();
        const trayFeat = session?.feature?.('tray') ?? null;
        run.check('trayFeatureRegistered', trayFeat !== null);
        if (!session || !trayFeat)
            return;

        run.moveAway();
        await waitConcealed(run);

        const m = primaryMonitorRect();
        const file1 = GLib.build_filenamev([run.outDir, 'tray-sample-1.txt']);
        const file2 = GLib.build_filenamev([run.outDir, 'tray-sample-2.png']);
        GLib.file_set_contents(file1, 'nusa-tray-sample-1\n');
        const pixbuf = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, true, 8, 24, 24);
        pixbuf.fill(0x2f8cffff);
        pixbuf.savev(file2, 'png', [], []);

        const uri1 = Gio.File.new_for_path(file1).get_uri();
        const uri2 = Gio.File.new_for_path(file2).get_uri();

        try {
            // 1. Gửi tray.add_uris -> Rust kiểm tra file, lưu tray.db và phát tray.status { count: 2 }.
            session.notchClient.send({t: 'tray.add_uris', uris: [uri1, uri2]});
            await run.waitFor(
                () => trayFeat.stats().itemCount === 2,
                'tray status count === 2 after add_uris',
                4000,
            );
            run.check('trayAddUrisUpdatesStatus', trayFeat.stats().itemCount === 2);

            // 2. Mở notch & bấm tab "Khay" (index 3) xác nhận view === 'tray' & itemCount === 2.
            if (!session.debugState.state.expanded) {
                if (!session.debugState.reveal.revealed)
                    await run.revealByPointer();
                await pointerClick(run, run.centerX(), m.y + 18);
                await run.waitFor(() => session.debugState.state.expanded, 'notch expanded for tray', 3000);
                await run.sleep(450);
            }

            if (session.debugState.state.view !== 'tray') {
                const pt = tabPoint(run, session.debugState.state.view, TAB_INDEX.tray);
                await pointerClick(run, pt.x, pt.y);
                await run.waitFor(() => session.debugState.state.view === 'tray', 'tray view active', 3000);
            }
            run.pointer.moveTo(Math.round(run.centerX()), Math.round(m.y + 80));

            const trayProbe = await run.probe('05-tray');
            run.check(
                'trayTabOpensView',
                trayProbe?.session?.state?.view === 'tray' && trayFeat.stats().itemCount === 2,
            );

            // 3. Kiểm quyền file tray.db (0o700/0o600) và tính bền vững qua kill -9.
            const dataDir = GLib.build_filenamev([GLib.get_user_data_dir(), 'nusa-island']);
            const dbPath = GLib.build_filenamev([dataDir, 'tray.db']);
            let auxModesOk = true;
            for (const ext of ['-wal', '-shm']) {
                const auxMode = unixMode(`${dbPath}${ext}`);
                if (auxMode !== null && auxMode !== 0o600)
                    auxModesOk = false;
            }
            run.check(
                'trayDbPermissions',
                unixMode(dataDir) === 0o700 && unixMode(dbPath) === 0o600 && auxModesOk,
            );

            // Reset bộ đếm tạm ở JS để chứng minh client mới sau kill -9 tự gửi lại tray.status(2).
            trayFeat.onMessage({t: 'tray.status', count: 0});
            const oldWin = P.notchWindow();
            GLib.spawn_command_line_sync(`kill -9 ${session.notchClient.pid}`);
            await run.waitFor(() => {
                const win = P.notchWindow();
                return win && win !== oldWin && P.isPinned(win);
            }, 'tray respawn pinned');
            await run.waitFor(
                () => trayFeat.stats().itemCount === 2,
                'tray.db persists 2 items across kill -9',
                5000,
            );
            run.check('trayDbPersistsAcrossCrash', trayFeat.stats().itemCount === 2);

            // 4. Đóng notch rồi giả lập _setDndActiveForTest tự mở thẳng vào view === 'tray'.
            run.moveAway();
            await waitConcealed(run);
            await run.sleep(600);

            const dndOpensBefore = trayFeat.stats().dndOpenCount;
            run.pointer.button(true);
            run.pointer.moveTo(Math.round(run.centerX()), Math.round(m.y + 2));
            trayFeat._setDndActiveForTest(true);
            try {
                await run.waitFor(
                    () => session.debugState.state.expanded === true &&
                        session.debugState.state.view === 'tray' &&
                        trayFeat.stats().dndOpenCount >= dndOpensBefore + 1,
                    'DND hover opens tray view directly',
                    3000,
                );
            } finally {
                trayFeat._setDndActiveForTest(false);
                run.pointer.button(false);
            }
            run.check(
                'trayDndAutoOpensDirectly',
                session.debugState.state.expanded === true &&
                session.debugState.state.view === 'tray' &&
                trayFeat.stats().dndOpenCount >= dndOpensBefore + 1,
            );

            // 5. Gọi tray.clear dọn sạch, trả last_view về 'home' và waitConcealed.
            session.notchClient.send({t: 'tray.clear'});
            await run.waitFor(() => trayFeat.stats().itemCount === 0, 'tray cleared', 3000);
            run.check('trayClearEmptiesItems', trayFeat.stats().itemCount === 0);

            await run.sleep(450);
            if (session.debugState.state.view !== 'home') {
                const homePt = tabPoint(run, session.debugState.state.view, TAB_INDEX.home);
                await pointerClick(run, homePt.x, homePt.y);
                await run.waitFor(() => session.debugState.state.view === 'home', 'return to home tab', 3000);
                await run.sleep(450);
            }

            run.moveAway();
            await waitConcealed(run);
            run.check(
                'trayReturnedHomeAndConcealed',
                !session.debugState.reveal.revealed && !session.debugState.state.expanded,
            );
        } finally {
            trayFeat._setDndActiveForTest(false);
            try {
                run.pointer.button(false);
            } catch {
                // Con trỏ ảo có thể chưa giữ nút.
            }
            try {
                session.notchClient.send({t: 'tray.clear'});
            } catch {
                // Client có thể đã đóng.
            }
            for (const tmp of [file1, file2]) {
                try {
                    Gio.File.new_for_path(tmp).delete(null);
                } catch {
                    // Tệp tạm đã bị xoá.
                }
            }
        }
    },
];
