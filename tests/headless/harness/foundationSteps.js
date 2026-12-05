// Kịch bản headless của Nền chung (T6, T7, T9): activity dài/ngắn, fullscreen, cooldown,
// bấm tab demo / Home / tab mờ, cross-fade, demo.fill 5 ô, kill -9 khi có activity, và chế độ không demo.

import GdkPixbuf from 'gi://GdkPixbuf';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import {PlainClient} from './plainClient.js';
import * as P from './probes.js';

const HIDE_DELAY_MS = 1000;
const HIDE_TOLERANCE_MS = 50;
const SHORT_ACTIVITY_MS = 1500;
const CONTENT_FADE_BUDGET_MS = 120 + 220 + 20; // CONTENT_FADE_OUT_S + CONTENT_FADE_IN_S + ~1 khung @60 Hz
const RESPAWN_LIMIT_MS = 2000;

const ORANGE = [255, 158, 28];
const GREEN = [61, 220, 133];
const BLUE = [64, 140, 255];
const MAGENTA = [230, 76, 204];
const CYAN = [38, 209, 225];
const YELLOW = [255, 219, 38];

function send(msg) {
    if (!P.session()?.notchClient?.send(msg))
        throw new Error(`could not send ${msg.t}`);
}

function rgbClose(actual, expected, tol = 28) {
    return actual !== null &&
        Math.abs(actual[0] - expected[0]) <= tol &&
        Math.abs(actual[1] - expected[1]) <= tol &&
        Math.abs(actual[2] - expected[2]) <= tol;
}

function isDividerGrey(rgb) {
    return rgb !== null &&
        Math.abs(rgb[0] - rgb[1]) <= 6 &&
        Math.abs(rgb[1] - rgb[2]) <= 6 &&
        rgb[0] >= 15 && rgb[0] <= 45;
}

async function capturePixbuf(run, x, y, w, h, tag) {
    const path = GLib.build_filenamev([run.outDir, `cap-${tag}-${GLib.get_monotonic_time()}.png`]);
    const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot_area(Math.round(x), Math.round(y), Math.round(w), Math.round(h), stream);
    stream.close(null);
    return GdkPixbuf.Pixbuf.new_from_file(path);
}

function pixelAt(pixbuf, x, y) {
    if (x < 0 || y < 0 || x >= pixbuf.get_width() || y >= pixbuf.get_height())
        return null;
    const pixels = pixbuf.get_pixels();
    const i = Math.floor(y) * pixbuf.get_rowstride() + Math.floor(x) * pixbuf.get_n_channels();
    return [pixels[i], pixels[i + 1], pixels[i + 2]];
}

async function samplePoint(run, point, tag) {
    const at = P.screenPoint(point);
    if (!at)
        return null;
    const pb = await capturePixbuf(run, at[0] - 2, at[1] - 2, 5, 5, tag);
    return pixelAt(pb, 2, 2);
}

async function sampleCollapsedColors(run, tag) {
    const dock = P.session().debugState.dock;
    const cw = dock ? dock.w : 232;
    const ch = dock ? dock.h : 34;
    const left = await samplePoint(run, {dx: 550 - cw / 2 + ch / 2, dy: ch / 2}, `${tag}-l`);
    const right = await samplePoint(run, {dx: 550 + cw / 2 - ch / 2, dy: ch / 2}, `${tag}-r`);
    return {left, right};
}

function waitFast(predicate, timeoutMs) {
    const startUs = GLib.get_monotonic_time();
    return new Promise(resolve => {
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, 2, () => {
            const ms = P.msSince(startUs);
            if (predicate() || ms >= timeoutMs) {
                resolve({ok: predicate(), ms});
                return GLib.SOURCE_REMOVE;
            }
            return GLib.SOURCE_CONTINUE;
        });
    });
}

async function waitConcealed(run) {
    await run.waitFor(() => !P.session()?.debugState?.reveal?.revealed && P.pickAt(P.PILL) !== 'notch',
        'notch to conceal', 4000);
}

/** @param {object} run Run trong extension.js (chạy khi NUSA_DEMO=1) */
export async function foundationSteps(run) {
    run.moveAway();
    if (P.session().debugState.isAutohidePanel) {
        await run.waitFor(() => P.session().debugState.dock === null, 'panel hidden before foundationSteps', 5000)
            .catch(() => {});
    }
    await waitConcealed(run);

    // 1. Activity dài bật khi notch ẩn → tự hiện dạng thu gọn, có nội dung demo trái/phải.
    send({t: 'demo.activity', kind: 'long', on: true});
    const actReveal = await run.waitPick(P.PILL, true, 1500);
    await run.sleep(500);
    const longColors = await sampleCollapsedColors(run, 'act-long');
    run.timing('foundationLongActivity', {revealMs: actReveal.ms, colors: longColors});
    run.check('activityRevealsCollapsedWithDemo',
        actReveal.ok &&
        P.session().debugState.reveal.reason === 'activity' &&
        rgbClose(longColors.left, ORANGE) &&
        rgbClose(longColors.right, GREEN));

    // 2. Activity dài tắt → ẩn sau hide-delay ±50 ms.
    send({t: 'demo.activity', kind: 'long', on: false});
    const hideDelay = await waitFast(() => !P.session()?.debugState?.reveal?.revealed, HIDE_DELAY_MS + 1000);
    const pickGone = await run.waitPick(P.PILL, false, 400);
    run.timing('foundationActivityHideDelayMs', hideDelay.ms);
    run.check('activityOffHidesAfterHideDelay',
        hideDelay.ok && pickGone.ok &&
        hideDelay.ms >= HIDE_DELAY_MS - HIDE_TOLERANCE_MS &&
        hideDelay.ms <= HIDE_DELAY_MS + HIDE_TOLERANCE_MS);

    // 3. Activity ngắn 1500 ms đè activity dài → đổi nội dung ngắn, hết hạn trả lại dài, không ẩn giữa chừng.
    send({t: 'demo.activity', kind: 'long', on: true});
    await run.waitPick(P.PILL, true, 1500);
    await run.sleep(450);
    let stayedRevealed = true;
    const watchId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 20, () => {
        if (!P.session()?.debugState?.reveal?.revealed || P.pickAt(P.PILL) !== 'notch')
            stayedRevealed = false;
        return GLib.SOURCE_CONTINUE;
    });
    let shortColors = null;
    let restoredColors = null;
    try {
        send({t: 'demo.activity', kind: 'short', on: true, ms: SHORT_ACTIVITY_MS});
        await run.sleep(550);
        shortColors = await sampleCollapsedColors(run, 'act-short');
        await run.sleep(SHORT_ACTIVITY_MS);
        restoredColors = await sampleCollapsedColors(run, 'act-restored');
    } finally {
        GLib.source_remove(watchId);
    }
    run.timing('foundationShortOverridesLong', {stayedRevealed, shortColors, restoredColors});
    run.check('shortActivityOverridesLongThenRestores',
        stayedRevealed &&
        rgbClose(shortColors.left, BLUE) && rgbClose(shortColors.right, YELLOW) &&
        rgbClose(restoredColors.left, ORANGE) && rgbClose(restoredColors.right, GREEN));
    send({t: 'demo.activity', kind: 'long', on: false});
    await waitConcealed(run);

    // 4. Activity khi fullscreen → không hiện; thoát fullscreen thì hiện.
    const plain = new PlainClient(GLib.build_filenamev([run.harnessDir, 'plainWindow.py']));
    try {
        await run.waitFor(() => plain.isShown(), 'plain window for fullscreen activity');
        plain.window.make_fullscreen();
        await run.waitFor(() => !P.layerActor().visible, 'layer hidden in fullscreen', 3000);
        send({t: 'demo.activity', kind: 'long', on: true});
        await run.sleep(350);
        const hiddenInFs = !P.layerActor().visible &&
            !P.session().debugState.reveal.revealed &&
            P.session().debugState.reveal.activity === true;
        plain.window.unmake_fullscreen();
        await run.waitFor(() => P.layerActor().visible, 'layer back after fullscreen', 3000);
        const afterFs = await run.waitPick(P.PILL, true, 1500);
        run.check('activityBlockedInFullscreenThenShowsAfter',
            hiddenInFs && afterFs.ok && P.session().debugState.reveal.reason === 'activity');
    } finally {
        send({t: 'demo.activity', kind: 'long', on: false});
        plain.destroy();
    }
    await waitConcealed(run);

    // 5. Activity khi đang trong cooldown sau đẩy mép → vẫn hiện.
    await run.sleep(600);
    await run.revealByPointer();
    run.moveAway();
    await waitFast(() => !P.session()?.debugState?.reveal?.revealed, 4000);
    const nowMs = GLib.get_monotonic_time() / 1000;
    const inCooldown = nowMs < P.session().debugState.reveal.cooldownUntil;
    send({t: 'demo.activity', kind: 'long', on: true});
    const cooldownReveal = await run.waitPick(P.PILL, true, 500);
    run.timing('foundationCooldownReveal', {inCooldown, revealMs: cooldownReveal.ms});
    run.check('activityRevealsDuringCooldown',
        inCooldown && cooldownReveal.ok && P.session().debugState.reveal.reason === 'activity');
    send({t: 'demo.activity', kind: 'long', on: false});
    await waitConcealed(run);

    // 6. Bấm tab demo / tab Home, tab mờ, vùng click 268.5 px, và thời gian cross-fade.
    await tabbarAndFillSteps(run);

    // 7. kill -9 tiến trình khi activity đang bật → respawn và hiện lại dạng thu gọn ≤ 2 s.
    send({t: 'demo.activity', kind: 'long', on: true});
    await run.waitPick(P.PILL, true, 1500);
    const oldWindow = P.notchWindow();
    const killStartUs = GLib.get_monotonic_time();
    GLib.spawn_command_line_sync(`kill -9 ${P.session().notchClient.pid}`);
    await run.waitFor(() => {
        const win = P.notchWindow();
        return win && win !== oldWindow && P.isPinned(win);
    }, 'respawn during activity', 5000);
    send({t: 'demo.activity', kind: 'long', on: true});
    const back = await run.waitPick(P.PILL, true, 1500);
    const respawnActivityMs = P.msSince(killStartUs);
    await run.sleep(HIDE_DELAY_MS + 250);
    const stillRevealed = P.pickAt(P.PILL) === 'notch';
    run.timing('foundationCrashWithActivityMs', respawnActivityMs);
    run.check('crashWithActivityRespawnsWithinTwoSeconds',
        back.ok && respawnActivityMs <= RESPAWN_LIMIT_MS && stillRevealed);
    send({t: 'demo.activity', kind: 'long', on: false});
    await waitConcealed(run);
}

async function tabbarAndFillSteps(run) {
    run.moveAway();
    send({t: 'reveal', on: true, reason: 'key'});
    await run.sleep(450);
    send({t: 'open', reason: 'key'});
    await run.waitFor(() => P.session()?.debugState?.state?.view === 'home', 'open home for tabbar', 2000);
    await run.sleep(500);

    const barWidth = 242 + 26.5;
    const barLeft = 550 - barWidth / 2;
    const barRight = 550 + barWidth / 2;
    const y = 146 + 10 + 13;
    run.check('tabbarClickRegionMatchesWidth',
        P.pickAt({dx: barLeft + 2, dy: y}) === 'notch' &&
        P.pickAt({dx: barRight - 2, dy: y}) === 'notch' &&
        P.pickAt({dx: barLeft - 3, dy: y}) !== 'notch' &&
        P.pickAt({dx: barRight + 3, dy: y}) !== 'notch');

    // Tab Lịch (index 2) đang mờ → bấm không đổi màn.
    const calendarX = barLeft + 5 + 73 + 26.5 + 26.5 / 2;
    await run.pointer.click(P.screenPoint({dx: calendarX, dy: y}));
    await run.sleep(250);
    run.check('dimmedTabDoesNotSwitch', P.session().debugState.state.view === 'home');

    // Bấm tab Demo → state đổi `demo`, cross-fade xong trong CONTENT_FADE_OUT_S + CONTENT_FADE_IN_S (+1 khung).
    const demoX = barLeft + 5 + 73 + 6 * 26.5 + 26.5 / 2;
    await run.pointer.click(P.screenPoint({dx: demoX, dy: y}));
    const clickUs = GLib.get_monotonic_time();
    await run.waitFor(() => P.session()?.debugState?.state?.view === 'demo', 'demo tab switch', 2000);
    const remainMs = Math.max(0, Math.round(CONTENT_FADE_BUDGET_MS - P.msSince(clickUs)));
    if (remainMs > 0)
        await run.sleep(remainMs);
    const midFadeRgb = await samplePoint(run, {dx: 550, dy: 70}, 'demo-fade-budget');
    await run.sleep(300);
    const settledRgb = await samplePoint(run, {dx: 550, dy: 70}, 'demo-fade-settled');
    run.timing('foundationTabCrossfade', {midFadeRgb, settledRgb});
    run.check('demoTabSwitchesView', P.session().debugState.state.view === 'demo');
    run.check('demoTabCrossfadeWithinBudget',
        rgbClose(midFadeRgb, BLUE) && rgbClose(settledRgb, BLUE) &&
        Math.abs(midFadeRgb[0] - settledRgb[0]) <= 8 &&
        Math.abs(midFadeRgb[1] - settledRgb[1]) <= 8 &&
        Math.abs(midFadeRgb[2] - settledRgb[2]) <= 8);

    // Bấm tab Home → quay lại `home`.
    const homeX = barLeft + 5 + 26.5 / 2;
    const demoY = 220 + 10 + 13;
    await run.pointer.click(P.screenPoint({dx: homeX, dy: demoY}));
    await run.waitFor(() => P.session()?.debugState?.state?.view === 'home', 'home tab switch back', 2000);
    await run.sleep(500);
    run.check('homeTabSwitchesBack', P.session().debugState.state.view === 'home');

    // demo.fill cả 5 ô → đủ 5 khối đúng toạ độ và 4 vạch chia không bị đè.
    for (const slot of ['media', 'timer', 'mixer', 'meters', 'week'])
        send({t: 'demo.fill', slot});
    await run.sleep(250);
    const homeOrigin = P.screenPoint({dx: 25, dy: 0});
    const pb = await capturePixbuf(run, homeOrigin[0], homeOrigin[1], 1050, 146, 'home-5-slots');
    const slotSamples = {
        media: pixelAt(pb, 112, 50),
        timer: pixelAt(pb, 354, 50),
        mixer: pixelAt(pb, 569, 50),
        meters: pixelAt(pb, 740, 50),
        week: pixelAt(pb, 938, 50),
    };
    const dividerSamples = [224, 483, 654, 825].map(x => pixelAt(pb, x, 50));
    run.timing('foundationHomeSlots', {slotSamples, dividerSamples});
    run.check('demoFillFiveHomeSlots',
        rgbClose(slotSamples.media, ORANGE) &&
        rgbClose(slotSamples.timer, GREEN) &&
        rgbClose(slotSamples.mixer, BLUE) &&
        rgbClose(slotSamples.meters, MAGENTA) &&
        rgbClose(slotSamples.week, CYAN) &&
        dividerSamples.every(isDividerGrey));

    for (const slot of ['media', 'timer', 'mixer', 'meters', 'week'])
        send({t: 'demo.fill', slot, on: false});
    send({t: 'close', reason: 'key'});
    run.moveAway();
    await run.sleep(500);
    send({t: 'reveal', on: false, reason: 'key'});
    await run.sleep(500);
}

/** @param {object} run Chạy khi không có NUSA_DEMO (kiểm không có tab demo và demo.* bị bỏ qua) */
export async function noDemoSteps(run) {
    run.moveAway();
    send({t: 'reveal', on: true, reason: 'key'});
    await run.sleep(450);
    send({t: 'open', reason: 'key'});
    await run.waitFor(() => P.session()?.debugState?.state?.view === 'home', 'open home without demo', 2000);
    await run.sleep(500);

    const barLeft = 550 - 242 / 2;
    const barRight = 550 + 242 / 2;
    const y = 146 + 10 + 13;
    run.check('noDemoTabbarWidth242',
        P.pickAt({dx: barLeft + 2, dy: y}) === 'notch' &&
        P.pickAt({dx: barRight - 2, dy: y}) === 'notch' &&
        P.pickAt({dx: barLeft - 3, dy: y}) !== 'notch' &&
        P.pickAt({dx: barRight + 3, dy: y}) !== 'notch');

    // Tab Lịch (index 2) đang mờ → bấm không đổi màn.
    const calendarX = barLeft + 5 + 73 + 26.5 + 26.5 / 2;
    await run.pointer.click(P.screenPoint({dx: calendarX, dy: y}));
    await run.sleep(250);
    run.check('dimmedTabDoesNotSwitch', P.session().debugState.state.view === 'home');

    send({t: 'close', reason: 'key'});
    run.moveAway();
    await run.sleep(500);
    send({t: 'reveal', on: false, reason: 'key'});
    await run.sleep(500);

    // Gửi demo.activity khi không có NUSA_DEMO: phải bị bỏ qua và ghi log phía client.
    send({t: 'demo.activity', kind: 'long', on: true});
    await run.sleep(350);
    run.check('demoMessagesIgnoredWithoutEnv',
        !P.session().debugState.reveal.activity &&
        !P.session().debugState.reveal.revealed &&
        P.pickAt(P.PILL) !== 'notch');
}
