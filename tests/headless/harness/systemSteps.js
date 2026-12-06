// Kịch bản headless Mốc 3 (T10):
// - OSD khi notch ẩn -> mở rộng > 250 px (312 × 34) trong 1500 ms rồi ẩn sau hide-delay;
// - OSD khi fullscreen / tắt system-takeover-osd -> notch không hiện, OSD gốc chạy;
// - Mở Home -> Mixer (<= 2 và > 2 app) & Meters hiển thị, click chỉnh mute/volume sinh system.audio_cmd;
// - Đóng Home -> 0 khung vẽ lại / 0 timer ở trạng thái nghỉ;
// - kill -9 client -> respawn và onClientReady() đồng bộ lại audio_state;
// - Dọn sạch hoàn toàn trước glassSteps.

import GdkPixbuf from 'gi://GdkPixbuf';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {PlainClient} from './plainClient.js';
import * as P from './probes.js';
import {SystemFakeBackend} from './systemFakeBackend.js';

const HIDE_DELAY_MS = 1000;
const SHORT_OSD_MS = 1500;
const MOTION_MS = 400;

function send(msg) {
    if (!P.session()?.notchClient?.send(msg))
        throw new Error(`could not send ${msg.t}`);
}

function getSettings() {
    return Main.extensionManager.lookup(P.PRODUCT)?.stateObj?.getSettings?.() ?? null;
}

async function waitConcealed(run, timeoutMs = 4500) {
    await run.waitFor(
        () => !P.session()?.debugState?.reveal?.revealed && P.pickAt(P.PILL) !== 'notch',
        'notch to conceal',
        timeoutMs,
    );
}

async function captureRegionHasInk(run, dx, dy, w, h, tag) {
    const origin = P.screenPoint({dx, dy});
    if (!origin)
        return false;
    const path = GLib.build_filenamev([run.outDir, `sys-${tag}-${GLib.get_monotonic_time()}.png`]);
    const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot_area(
        Math.round(origin[0]),
        Math.round(origin[1]),
        Math.round(w),
        Math.round(h),
        stream,
    );
    stream.close(null);
    const pb = GdkPixbuf.Pixbuf.new_from_file(path);
    const pixels = pb.get_pixels();
    const stride = pb.get_rowstride();
    const channels = pb.get_n_channels();
    let brightPixels = 0;
    for (let row = 0; row < pb.get_height(); row += 2) {
        for (let col = 0; col < pb.get_width(); col += 2) {
            const i = row * stride + col * channels;
            if (pixels[i] > 30 || pixels[i + 1] > 30 || pixels[i + 2] > 30)
                brightPixels++;
        }
    }
    return brightPixels > 10;
}

function readProcTicks(pid) {
    if (!pid)
        return 0;
    const [, bytes] = GLib.file_get_contents(`/proc/${pid}/stat`);
    const fields = new TextDecoder().decode(bytes).split(') ')[1].split(' ');
    return Number(fields[11]) + Number(fields[12]);
}

async function measureClientRest(run, durationMs) {
    let stageFrames = 0;
    let windowDamaged = 0;
    const paintId = global.stage.connect('after-paint', () => stageFrames++);
    const winActor = P.notchWindow()?.get_compositor_private() ?? null;
    const damageId = winActor ? winActor.connect('damaged', () => windowDamaged++) : 0;
    const pid = P.session()?.notchClient?.pid ?? null;
    const startTicks = readProcTicks(pid);
    try {
        await run.sleep(durationMs);
    } finally {
        global.stage.disconnect(paintId);
        if (winActor && damageId)
            winActor.disconnect(damageId);
    }
    const clientTicks = readProcTicks(pid) - startTicks;
    return {windowDamaged, stageFrames, clientTicks};
}

/** @param {object} run Run trong extension.js */
async function runSystemScenario(run) {
    run.moveAway();
    if (P.session()?.debugState?.isAutohidePanel) {
        await run.waitFor(() => P.session()?.debugState?.dock === null, 'panel hidden before systemSteps', 5000)
            .catch(() => {});
    }
    await waitConcealed(run);

    const settings = getSettings();
    settings?.set_boolean('system-takeover-osd', true);

    const backend = new SystemFakeBackend();
    try {
        // 1. OSD khi notch ẩn -> hiện 390 × 43 khi dính mép hoặc vừa khít viên nang 275 px khi ghép thanh (cùng hidetopbar).
        backend.resetCounters();
        backend.triggerOsd({iconName: 'audio-volume-medium-symbolic', label: 'Headphones', level: 0.65});
        const osdReveal = await run.waitPick(P.PILL, true, 1500);
        await run.sleep(MOTION_MS + 80);

        const isDocked = P.session().debugState.dock !== null;
        const isAutohide = P.session().debugState.isAutohidePanel;
        const wideLeft = P.pickAt({dx: 515, dy: isDocked ? 16 : 20});
        const wideRight = P.pickAt({dx: 865, dy: isDocked ? 16 : 20});
        const boundsOk = isDocked
            ? (P.pickAt(P.PILL) === 'notch' && wideLeft !== 'notch' && wideRight !== 'notch')
            : (wideLeft === 'notch' && wideRight === 'notch');
        const unifiedPanelOk = !isAutohide || (isDocked && Main.layoutManager.panelBox.visible);
        const primaryIdx = Main.layoutManager.primaryIndex ?? 0;
        const suppressedNative = backend.nativeShowCalls.filter(c => c.monitorIndex === primaryIdx).length === 0 &&
            backend.nativeCancelCalls.includes(primaryIdx);
        run.timing('systemOsdWide', {revealMs: osdReveal.ms, isDocked, wideLeft, wideRight, suppressedNative});
        run.check('systemOsdExpandsWideAndSuppressesNative',
            osdReveal.ok &&
            boundsOk &&
            unifiedPanelOk &&
            P.session().debugState.reveal.activity === true &&
            suppressedNative);

        await run.sleep(SHORT_OSD_MS + HIDE_DELAY_MS + 500);
        await waitConcealed(run, 3000);
        run.check('systemOsdHidesAfterDelay',
            !P.session().debugState.reveal.revealed &&
            !P.session().debugState.reveal.activity &&
            P.pickAt(P.PILL) !== 'notch');

        // 2. OSD khi fullscreen -> notch ẩn, OSD gốc của GNOME Shell chạy.
        const plain = new PlainClient(GLib.build_filenamev([run.harnessDir, 'plainWindow.py']));
        try {
            await run.waitFor(() => plain.isShown(), 'plain window for system fullscreen OSD');
            plain.window.make_fullscreen();
            await run.waitFor(() => !P.layerActor().visible, 'layer hidden in fullscreen for OSD', 3000);
            backend.resetCounters();
            backend.triggerOsd({iconName: 'display-brightness-symbolic', level: 0.8, useShowAll: true});
            await run.sleep(300);
            const nativeRan = backend.nativeShowCalls.some(c => c.monitorIndex === primaryIdx);
            const notchStayedHidden = !P.layerActor().visible &&
                !P.session().debugState.reveal.revealed &&
                !P.session().debugState.reveal.activity;
            plain.window.unmake_fullscreen();
            await run.waitFor(() => P.layerActor().visible, 'layer back after system fullscreen', 3000);
            run.check('systemOsdPassthroughInFullscreen', nativeRan && notchStayedHidden);
        } finally {
            plain.destroy();
        }
        Main.osdWindowManager.hideAll?.();
        await waitConcealed(run);

        // 3. Tắt system-takeover-osd -> OSD gốc chạy, notch không hiện.
        settings?.set_boolean('system-takeover-osd', false);
        backend.resetCounters();
        backend.triggerOsd({iconName: 'audio-volume-high-symbolic', level: 0.9});
        await run.sleep(300);
        run.check('systemTakeoverDisabledRunsNativeOsd',
            backend.nativeShowCalls.some(c => c.monitorIndex === primaryIdx) &&
            !P.session().debugState.reveal.revealed &&
            !P.session().debugState.reveal.activity);
        Main.osdWindowManager.hideAll?.();
        settings?.set_boolean('system-takeover-osd', true);

        // 4. Mở Home với <= 2 app và > 2 app -> đủ Mixer & Meters, click chỉnh âm thanh sinh system.audio_cmd.
        backend.setAudioPreset('two-apps');
        await run.sleep(150);
        send({t: 'reveal', on: true, reason: 'key'});
        await run.sleep(MOTION_MS + 100);
        send({t: 'open', reason: 'key'});
        await run.waitFor(() => P.session()?.debugState?.state?.view === 'home', 'open home for system slots', 2000);
        await run.sleep(500);

        // Home 3 ô rộng 708 px từ dx = 336: Mixer ở dx = 617..830, Meters ở dx = 831..1044.
        const mixerPicked = P.pickAt({dx: 617 + 106, dy: 90}) === 'notch';
        const metersPicked = P.pickAt({dx: 831 + 106, dy: 90}) === 'notch';
        const mixerInk = await captureRegionHasInk(run, 617, 32, 213, 138, 'mixer-two');
        const metersInk = await captureRegionHasInk(run, 831, 32, 213, 138, 'meters');

        backend.setAudioPreset('four-apps');
        await run.sleep(200);
        const mixerFourInk = await captureRegionHasInk(run, 617, 32, 213, 138, 'mixer-four');

        // Click icon mute loa chính (dx = 617 + 29 = 646, dy = 52), thanh âm lượng (dx = 617 + 140 = 757, dy = 52),
        // và icon mute app đầu tiên (dx = 646, dy = 91).
        backend.resetCounters();
        await run.pointer.click(P.screenPoint({dx: 646, dy: 52}));
        await run.waitFor(() => backend.commands.some(c => c.type === 'mute' && c.id === 1),
            'master mute audio_cmd', 1500);
        await run.pointer.click(P.screenPoint({dx: 757, dy: 52}));
        await run.waitFor(() => backend.commands.some(c => c.type === 'volume' && c.id === 1),
            'master volume audio_cmd', 1500);
        await run.pointer.click(P.screenPoint({dx: 646, dy: 91}));
        await run.waitFor(() => backend.commands.some(c => c.type === 'mute' && c.id === 101),
            'app stream mute audio_cmd', 1500);

        run.check('systemHomeMixerAndMetersInteractive',
            mixerPicked && metersPicked && mixerInk && metersInk && mixerFourInk &&
            backend.masterSink.get_is_muted() === true);

        // 5. Đóng Home -> đợi tween ẩn 400 ms xong hẳn rồi kiểm client không vẽ lại và không tốn CPU ở trạng thái nghỉ.
        send({t: 'close', reason: 'key'});
        run.moveAway();
        await run.sleep(MOTION_MS + 200);
        send({t: 'reveal', on: false, reason: 'key'});
        await waitConcealed(run, 3000);
        await run.sleep(MOTION_MS + 250);
        const rest = await measureClientRest(run, 2500);
        run.timing('systemHomeClosedRestFrames', rest);
        run.check('systemHomeClosedZeroTimersAtRest',
            rest.windowDamaged === 0 && rest.clientTicks === 0);

        // 6. kill -9 client -> respawn và onClientReady() đồng bộ lại system.audio_state.
        const oldWindow = P.notchWindow();
        GLib.spawn_command_line_sync(`kill -9 ${P.session().notchClient.pid}`);
        await run.waitFor(() => {
            const win = P.notchWindow();
            return win && win !== oldWindow && P.isPinned(win);
        }, 'respawn for system audio resync', 5000);
        await run.sleep(300);

        backend.resetCounters();
        send({t: 'reveal', on: true, reason: 'key'});
        await run.sleep(MOTION_MS + 100);
        send({t: 'open', reason: 'key'});
        await run.waitFor(() => P.session()?.debugState?.state?.view === 'home', 'reopen home after crash', 2000);
        await run.sleep(500);
        await run.pointer.click(P.screenPoint({dx: 646, dy: 91}));
        await run.waitFor(() => backend.commands.some(c => c.type === 'mute' && c.id === 101),
            'app stream mute after respawn resync', 1500);
        run.check('systemCrashRespawnResyncsAudioState',
            backend.commands.some(c => c.type === 'mute' && c.id === 101));

        // 7. Mốc 3b (View::MusicOutput): từ Home → tab Music → nút Loa → chọn đầu ra thứ 2 → "← Nhạc" → về Home & ẩn.
        backend.resetCounters();
        const hasDemo = GLib.getenv('NUSA_DEMO') === '1';
        const barWidth = hasDemo ? 302.5 + 33.125 : 302.5;
        const barLeft = 690 - barWidth / 2;
        const pillW = barWidth - 12.5 - (hasDemo ? 7 : 6) * 33.125;
        const musicTabX = barLeft + 6.25 + pillW + 33.125 / 2;
        const homeTabY = 183 + 12.5 + 33.75 / 2;
        await run.pointer.click(P.screenPoint({dx: musicTabX, dy: homeTabY}));
        await run.waitFor(() => P.session()?.debugState?.state?.view === 'music',
            'open music view for M3b output selection', 2000);
        await run.sleep(MOTION_MS + 150);

        await run.pointer.click(P.screenPoint({dx: 462 + 416.25, dy: 191.25}));
        await run.waitFor(() => P.session()?.debugState?.state?.view === 'music-output',
            'open View::MusicOutput via speaker button', 2000);
        await run.sleep(MOTION_MS + 150);

        const outputInk = await captureRegionHasInk(run, 462, 0, 456, 464, 'music-output');
        // Hàng thiết bị đầu ra thứ 2 (`id: 2` "Nusa Headphones"): SCROLL_Y = 137.5, ROW_H = 48, SPACING = 8 → tâm dy = 217.5.
        await run.pointer.click(P.screenPoint({dx: 462 + 200, dy: 217.5}));
        await run.waitFor(() => backend.commands.some(c => c.type === 'output' && c.id === 2),
            'set_output command for second output device', 2000);
        const switchedToHeadphones = backend.control.defaultSink?.get_id?.() === 2;

        // Chuyển nhanh sang tab "Ứng dụng" rồi bấm "← Nhạc" quay về View::Music.
        await run.pointer.click(P.screenPoint({dx: 462 + 398.125, dy: 47.5}));
        await run.sleep(200);
        const outputAppsInk = await captureRegionHasInk(run, 462, 137.5, 426, 310, 'music-output-apps');

        await run.pointer.click(P.screenPoint({dx: 462 + 61.25, dy: 47.5}));
        await run.waitFor(() => P.session()?.debugState?.state?.view === 'music',
            'return to View::Music via back pill', 2000);
        await run.sleep(MOTION_MS + 150);

        // Đặt lại last_view về 'home' rồi đóng và chờ ẩn hẳn.
        const homeTabX = barLeft + 6.25 + 33.125 / 2;
        const musicTabY = 241 + 12.5 + 33.75 / 2;
        await run.pointer.click(P.screenPoint({dx: homeTabX, dy: musicTabY}));
        await run.waitFor(() => P.session()?.debugState?.state?.view === 'home',
            'reset view to home after M3b', 2000);
        await run.sleep(MOTION_MS + 150);

        send({t: 'close', reason: 'key'});
        run.moveAway();
        await run.sleep(MOTION_MS + 150);
        send({t: 'reveal', on: false, reason: 'key'});
        await waitConcealed(run, 3000);

        run.check('systemMusicOutputSelection',
            outputInk && outputAppsInk && switchedToHeadphones &&
            backend.commands.some(c => c.type === 'output' && c.id === 2) &&
            !P.session().debugState.reveal.revealed);
    } finally {
        backend.restore();
        settings?.set_boolean('system-takeover-osd', true);
        try {
            const curView = P.session()?.debugState?.state?.view;
            if (curView && curView !== 'home' && P.session()?.debugState?.state?.expanded) {
                const hasDemo = GLib.getenv('NUSA_DEMO') === '1';
                const barWidth = hasDemo ? 302.5 + 33.125 : 302.5;
                const barLeft = 690 - barWidth / 2;
                const homeTabX = barLeft + 6.25 + 33.125 / 2;
                const panelH = curView === 'music-output' ? 464 : curView === 'music' ? 241 : 183;
                await run.pointer.click(P.screenPoint({dx: homeTabX, dy: panelH + 12.5 + 33.75 / 2}));
                await run.waitFor(() => P.session()?.debugState?.state?.view === 'home',
                    'cleanup reset to home', 1500).catch(() => {});
                await run.sleep(MOTION_MS + 100);
            }
            send({t: 'close', reason: 'key'});
            run.moveAway();
            await run.sleep(MOTION_MS + 150);
            send({t: 'reveal', on: false, reason: 'key'});
        } catch {
            // Bỏ qua nếu tiến trình đang dừng.
        }
        await waitConcealed(run, 4000).catch(() => {});
        await run.waitFor(() => !P.session()?.debugState?.reveal?.activity, 'system activity cleared', 3000)
            .catch(() => {});
    }
}

export const steps = [runSystemScenario];
