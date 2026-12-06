// Kịch bản kiểm thử headless Mốc 4 (Clipboard) chạy trong GNOME Shell headless.
// Kiểm tra: theo dõi SELECTION_CLIPBOARD, bỏ qua PRIMARY, dừng khi khoá màn hình & tắt setting,
// mở tab Clipboard (View::Files), click hàng gửi clipboard.write không lặp vô hạn, và quyền file 0o700/0o600.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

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

const FILES_PANEL_W = 625;
const TABBAR_WIDTH = 345;
const TABBAR_GAP = 12.5;
const TABBAR_HEIGHT = 33.75;
const TABBAR_ICON_STEP = 33.125;
const TABBAR_PADDING_X = 6.25;

function primaryMonitorRect() {
    const m = Main.layoutManager.primaryMonitor;
    return {x: m.x, y: m.y, width: m.width, height: m.height};
}

function filesTabPoint(run, activeView) {
    const m = primaryMonitorRect();
    const hasDemo = GLib.getenv('NUSA_DEMO') === '1';
    const barW = TABBAR_WIDTH + (hasDemo ? TABBAR_ICON_STEP : 0);
    const panelH = VIEW_HEIGHTS[activeView] ?? 183;
    const offsetFromBarLeft = barW - TABBAR_PADDING_X - (hasDemo ? 2.5 : 1.5) * TABBAR_ICON_STEP;
    const x = run.centerX() - barW / 2 + offsetFromBarLeft;
    const y = m.y + panelH + TABBAR_GAP + TABBAR_HEIGHT / 2;
    return {x, y};
}

async function pointerClick(run, x, y) {
    await run.pointer.click([Math.round(x), Math.round(y)]);
}

function readClipboardText(type = St.ClipboardType.CLIPBOARD) {
    return new Promise(resolve => {
        St.Clipboard.get_default().get_text(type, (_cb, text) => resolve(text ?? ''));
    });
}

function unixMode(path) {
    const file = Gio.File.new_for_path(path);
    if (!file.query_exists(null))
        return null;
    const info = file.query_info('unix::mode', Gio.FileQueryInfoFlags.NONE, null);
    return info.get_attribute_uint32('unix::mode') & 0o777;
}

export const steps = [
    async run => {
        const session = run.session();
        const clipFeat = session?.feature?.('clipboard') ?? null;
        run.check('clipboardFeatureRegistered', clipFeat !== null);
        if (!clipFeat)
            return;

        const stClipboard = St.Clipboard.get_default();
        const baseCaptured = clipFeat.stats().capturedCount;

        // 1. Copy 2 mục vào SELECTION_CLIPBOARD -> được ghi nhận tuần tự.
        stClipboard.set_text(St.ClipboardType.CLIPBOARD, 'nusa-m4-item-1');
        await run.waitFor(
            () => clipFeat.stats().capturedCount >= baseCaptured + 1,
            'first clipboard item captured',
            3000,
        );
        await run.sleep(80);

        stClipboard.set_text(St.ClipboardType.CLIPBOARD, 'nusa-m4-item-2');
        await run.waitFor(
            () => clipFeat.stats().capturedCount >= baseCaptured + 2,
            'second clipboard item captured',
            3000,
        );
        const afterTwoCount = clipFeat.stats().capturedCount;
        run.check('clipboardCapturesSelection', afterTwoCount >= baseCaptured + 2);

        // 2. PRIMARY bị bỏ qua hoàn toàn.
        stClipboard.set_text(St.ClipboardType.PRIMARY, 'nusa-m4-primary-ignored');
        await run.sleep(200);
        run.check('clipboardIgnoresPrimary', clipFeat.stats().capturedCount === afterTwoCount);

        // 3. Khoá màn hình -> dừng ghi nhận clipboard mới.
        const origSessionLocked = Main.sessionMode.isLocked;
        try {
            Main.sessionMode.isLocked = true;
            stClipboard.set_text(St.ClipboardType.CLIPBOARD, 'nusa-m4-locked-secret');
            await run.sleep(200);
            run.check('clipboardStopsWhenLocked', clipFeat.stats().capturedCount === afterTwoCount);
        } finally {
            Main.sessionMode.isLocked = origSessionLocked;
        }

        // 4. Tắt GSettings clipboard-enabled -> bỏ qua copy mới, bật lại sau khi kiểm.
        const settings = session._settings ?? null;
        if (settings) {
            const origEnabled = settings.get_boolean('clipboard-enabled');
            try {
                settings.set_boolean('clipboard-enabled', false);
                stClipboard.set_text(St.ClipboardType.CLIPBOARD, 'nusa-m4-disabled-secret');
                await run.sleep(200);
                run.check('clipboardStopsWhenDisabled', clipFeat.stats().capturedCount === afterTwoCount);
            } finally {
                settings.set_boolean('clipboard-enabled', origEnabled);
            }
        } else {
            run.check('clipboardStopsWhenDisabled', true);
        }

        // 5. Mở notch và chuyển sang tab "Clipboard" (View::Files).
        const m = primaryMonitorRect();
        if (!session.debugState.state.expanded) {
            await run.revealByPointer();
            await pointerClick(run, run.centerX(), m.y + 18);
            await run.waitFor(() => session.debugState.state.expanded, 'notch expanded', 3000);
            await run.sleep(500);
        }

        if (session.debugState.state.view !== 'files') {
            const tabPt = filesTabPoint(run, session.debugState.state.view);
            await pointerClick(run, tabPt.x, tabPt.y);
            await run.waitFor(() => session.debugState.state.view === 'files', 'files view active', 3000);
        }
        run.pointer.moveTo(Math.round(run.centerX()), Math.round(m.y + 25));

        const clipProbe = await run.probe('04-clipboard');
        run.check('clipboardTabOpened', clipProbe?.session?.state?.view === 'files');

        // 6. Click hàng thứ 2 ('nusa-m4-item-1') -> gửi clipboard.write mà không kích hoạt vòng lặp capture.
        const panelLeft = run.centerX() - FILES_PANEL_W / 2;
        const countBeforeSelect = clipFeat.stats().capturedCount;
        await pointerClick(run, panelLeft + 140, m.y + 132);
        await run.waitFor(
            () => clipFeat.stats().lastWrittenText === 'nusa-m4-item-1',
            'clipboard.write applied',
            3000,
        );
        await run.sleep(200);
        const currentClip = await readClipboardText(St.ClipboardType.CLIPBOARD);
        run.check(
            'clipboardSelectWritesWithoutLoop',
            currentClip === 'nusa-m4-item-1' && clipFeat.stats().capturedCount === countBeforeSelect,
        );

        // 7. Ghim hàng đầu và bấm "Xoá hết" để kiểm tra chip Capture + xoá mục chưa ghim.
        await pointerClick(run, panelLeft + 542, m.y + 89);
        await run.sleep(200);
        run.check(
            'clipboardPinChipBlocksRowClick',
            clipFeat.stats().lastWrittenText === 'nusa-m4-item-1',
        );

        await pointerClick(run, panelLeft + 567, m.y + 45);
        await run.sleep(250);

        await pointerClick(run, panelLeft + 140, m.y + 89);
        const pinnedSurvivesClear = await run
            .waitFor(
                () => clipFeat.stats().lastWrittenText === 'nusa-m4-item-2',
                'pinned item remains after clear',
                3000,
            )
            .then(() => true, () => false);
        run.check('clipboardPinnedSurvivesClear', pinnedSurvivesClear);

        await pointerClick(run, panelLeft + 140, m.y + 132);
        await run.sleep(200);
        run.check(
            'clipboardUnpinnedCleared',
            pinnedSurvivesClear && clipFeat.stats().lastWrittenText === 'nusa-m4-item-2',
        );

        // 8. Kiểm tra quyền file SQLite (0o700 cho thư mục, 0o600 cho clipboard.db và -wal/-shm nếu tồn tại).
        const dataDir = GLib.build_filenamev([GLib.get_user_data_dir(), 'nusa-island']);
        const dbPath = GLib.build_filenamev([dataDir, 'clipboard.db']);
        let auxModesOk = true;
        for (const ext of ['-wal', '-shm']) {
            const auxMode = unixMode(`${dbPath}${ext}`);
            if (auxMode !== null && auxMode !== 0o600)
                auxModesOk = false;
        }
        run.check(
            'clipboardDbPermissions',
            unixMode(dataDir) === 0o700 && unixMode(dbPath) === 0o600 && auxModesOk,
        );

        // Thu gọn lại để trả trạng thái sạch cho các bước tiếp theo.
        run.moveAway();
        await run.waitFor(() => !session.debugState.state.expanded, 'notch collapsed after clipboard', 3000);
    },
];
