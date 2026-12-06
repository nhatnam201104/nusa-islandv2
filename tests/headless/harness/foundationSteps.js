// Kịch bản headless của Nền chung (T6, T7, T9): activity dài/ngắn, fullscreen, cooldown,
// bấm tab demo / Home / tab mờ, cross-fade, demo.fill 5 ô, kill -9 khi có activity, và chế độ không demo.

import Clutter from 'gi://Clutter';
import GdkPixbuf from 'gi://GdkPixbuf';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {PlainClient} from './plainClient.js';
import * as P from './probes.js';

const HIDE_DELAY_MS = 1000;
const HIDE_TOLERANCE_MS = 50;
const SHORT_ACTIVITY_MS = 1500;
const CONTENT_FADE_BUDGET_MS = 120 + 220 + 20; // CONTENT_FADE_OUT_S + CONTENT_FADE_IN_S + ~1 khung @60 Hz
const RESPAWN_LIMIT_MS = 2000;

const CENTER_X = 690;
const COLLAPSED_W = 290;
const COLLAPSED_H = 43;
const TABBAR_W = 345;
const TABBAR_H = 33.75;
const TABBAR_GAP = 12.5;
const TABBAR_STEP = 33.125;
const TABBAR_PAD_X = 6.25;
const TABBAR_PILL_W = 100.625;
const HOME_W_FULL = 1312;
const HOME_H = 183;
const DEMO_H = 275;
const DEFAULT_HOME_SLOTS = ['media', 'timer', 'mixer', 'meters', 'week'];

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
    const cw = dock ? dock.w : COLLAPSED_W;
    const ch = dock ? dock.h : COLLAPSED_H;
    const left = await samplePoint(run, {dx: CENTER_X - cw / 2 + ch / 2, dy: ch / 2}, `${tag}-l`);
    const right = await samplePoint(run, {dx: CENTER_X + cw / 2 - ch / 2, dy: ch / 2}, `${tag}-r`);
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

    // 1. Activity dài (Long) giữ ẩn mặc định; chủ động hiện bằng con trỏ thấy màu Long, rời chuột thì ẩn lại sau hide-delay dù Long vẫn bật.
    send({t: 'demo.activity', kind: 'long', on: true});
    await run.sleep(350);
    const longHiddenByDefault = !P.session().debugState.reveal.revealed &&
        P.pickAt(P.PILL) !== 'notch' &&
        P.session().debugState.reveal.activityKind === 'long' &&
        P.session().debugState.reveal.activity === false;
    run.check('longActivityHiddenByDefault', longHiddenByDefault);

    await run.sleep(500);
    const ptrReveal = await run.revealByPointer();
    run.pointer.moveTo(run.centerX(), P.monitor().y + 120);
    await run.sleep(25);
    run.pointer.moveTo(...P.screenPoint(P.PILL));
    await run.waitFor(
        () => P.session()?.debugState?.reveal?.hovered === true,
        'hovered true on collapsed pill (long)',
        400,
    ).catch(() => {});
    run.moveAway();
    await run.waitFor(
        () => !P.session()?.debugState?.reveal?.hovered,
        'hovered false after moveAway (long)',
        400,
    ).catch(() => {});
    const leaveLongUs = GLib.get_monotonic_time();
    await run.sleep(250);
    const longColors = await sampleCollapsedColors(run, 'act-long');
    const longHide = await waitFast(() => !P.session()?.debugState?.reveal?.revealed, HIDE_DELAY_MS + 1000);
    const longHideMs = P.msSince(leaveLongUs);
    const longPickGone = await run.waitPick(P.PILL, false, 400);
    run.timing('foundationLongActivity', {revealMs: ptrReveal.ms, hideMs: longHideMs, colors: longColors});
    run.check('longActivityShowsOnRevealAndHidesAfterLeave',
        ptrReveal.ok &&
        rgbClose(longColors.left, ORANGE) &&
        rgbClose(longColors.right, GREEN) &&
        longHide.ok &&
        longPickGone.ok &&
        longHideMs >= HIDE_DELAY_MS - HIDE_TOLERANCE_MS &&
        longHideMs <= HIDE_DELAY_MS + 250);
    send({t: 'demo.activity', kind: 'long', on: false});
    await waitConcealed(run);

    // 2. Activity ngắn (Short, 1500 ms) tự hiện ngay rồi ẩn sau hide-delay ±150 ms.
    send({t: 'demo.activity', kind: 'short', on: true, ms: SHORT_ACTIVITY_MS});
    const actReveal = await run.waitPick(P.PILL, true, 1500);
    await run.sleep(450);
    const shortOnlyColors = await sampleCollapsedColors(run, 'act-short-only');
    await waitFast(() => !P.session()?.debugState?.reveal?.activity, SHORT_ACTIVITY_MS + 800);
    const expiredUs = GLib.get_monotonic_time();
    const hideDelay = await waitFast(() => !P.session()?.debugState?.reveal?.revealed, HIDE_DELAY_MS + 1000);
    const shortHideMs = P.msSince(expiredUs);
    const pickGone = await run.waitPick(P.PILL, false, 400);
    run.timing('foundationActivityHideDelayMs', shortHideMs);
    run.check('activityRevealsCollapsedWithDemo',
        actReveal.ok &&
        P.session().debugState.reveal.reason === 'activity' &&
        rgbClose(shortOnlyColors.left, BLUE) &&
        rgbClose(shortOnlyColors.right, YELLOW));
    run.check('activityOffHidesAfterHideDelay',
        hideDelay.ok && pickGone.ok &&
        shortHideMs >= HIDE_DELAY_MS - HIDE_TOLERANCE_MS &&
        shortHideMs <= HIDE_DELAY_MS + 200);

    // 3. Activity ngắn 1500 ms đè activity dài → tự hiện nội dung ngắn, hết hạn trả lại dài trong cửa sổ hide-delay rồi mới ẩn.
    send({t: 'demo.activity', kind: 'long', on: true});
    await run.sleep(250);
    const hiddenBeforeShort = !P.session().debugState.reveal.revealed && P.pickAt(P.PILL) !== 'notch';
    send({t: 'demo.activity', kind: 'short', on: true, ms: SHORT_ACTIVITY_MS});
    await run.waitPick(P.PILL, true, 1500);
    let stayedRevealed = true;
    const watchId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 20, () => {
        if (!P.session()?.debugState?.reveal?.revealed || P.pickAt(P.PILL) !== 'notch')
            stayedRevealed = false;
        return GLib.SOURCE_CONTINUE;
    });
    let shortColors = null;
    let restoredColors = null;
    try {
        await run.sleep(550);
        shortColors = await sampleCollapsedColors(run, 'act-short');
        await waitFast(() => !P.session()?.debugState?.reveal?.activity, SHORT_ACTIVITY_MS + 500);
        await run.sleep(420);
        restoredColors = await sampleCollapsedColors(run, 'act-restored');
    } finally {
        GLib.source_remove(watchId);
    }
    await waitConcealed(run);
    run.timing('foundationShortOverridesLong', {hiddenBeforeShort, stayedRevealed, shortColors, restoredColors});
    run.check('shortActivityOverridesLongThenRestores',
        hiddenBeforeShort &&
        stayedRevealed &&
        rgbClose(shortColors.left, BLUE) && rgbClose(shortColors.right, YELLOW) &&
        rgbClose(restoredColors.left, ORANGE) && rgbClose(restoredColors.right, GREEN) &&
        !P.session().debugState.reveal.revealed);
    send({t: 'demo.activity', kind: 'long', on: false});
    await waitConcealed(run);

    // 4. Activity ngắn khi fullscreen → không hiện; thoát fullscreen thì hiện.
    const plain = new PlainClient(GLib.build_filenamev([run.harnessDir, 'plainWindow.py']));
    try {
        await run.waitFor(() => plain.isShown(), 'plain window for fullscreen activity');
        plain.window.make_fullscreen();
        await run.waitFor(() => !P.layerActor().visible, 'layer hidden in fullscreen', 3000);
        send({t: 'demo.activity', kind: 'short', on: true, ms: 4000});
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
        send({t: 'demo.activity', kind: 'short', on: false});
        plain.destroy();
    }
    await waitConcealed(run);

    // 5. Activity ngắn khi đang trong cooldown sau đẩy mép → vẫn hiện.
    await run.sleep(600);
    await run.revealByPointer();
    run.moveAway();
    await waitFast(() => !P.session()?.debugState?.reveal?.revealed, 4000);
    const nowMs = GLib.get_monotonic_time() / 1000;
    const inCooldown = nowMs < P.session().debugState.reveal.cooldownUntil;
    send({t: 'demo.activity', kind: 'short', on: true, ms: 2000});
    const cooldownReveal = await run.waitPick(P.PILL, true, 500);
    run.timing('foundationCooldownReveal', {inCooldown, revealMs: cooldownReveal.ms});
    run.check('activityRevealsDuringCooldown',
        inCooldown && cooldownReveal.ok && P.session().debugState.reveal.reason === 'activity');
    send({t: 'demo.activity', kind: 'short', on: false});
    await waitConcealed(run);

    // 6. Bấm tab demo / tab Home, tab mờ, vùng click 276 pt (345 px), và thời gian cross-fade.
    await tabbarAndFillSteps(run);

    // 7. kill -9 tiến trình khi Short activity đang bật → respawn và hiện lại dạng thu gọn ≤ 2 s.
    send({t: 'demo.activity', kind: 'short', on: true, ms: 4000});
    await run.waitPick(P.PILL, true, 1500);
    const oldWindow = P.notchWindow();
    const killStartUs = GLib.get_monotonic_time();
    GLib.spawn_command_line_sync(`kill -9 ${P.session().notchClient.pid}`);
    await run.waitFor(() => {
        const win = P.notchWindow();
        return win && win !== oldWindow && P.isPinned(win);
    }, 'respawn during activity', 5000);
    send({t: 'demo.activity', kind: 'short', on: true, ms: 4000});
    const back = await run.waitPick(P.PILL, true, 1500);
    const respawnActivityMs = P.msSince(killStartUs);
    await run.sleep(HIDE_DELAY_MS + 250);
    const stillRevealed = P.pickAt(P.PILL) === 'notch';
    run.timing('foundationCrashWithActivityMs', respawnActivityMs);
    run.check('crashWithActivityRespawnsWithinTwoSeconds',
        back.ok && respawnActivityMs <= RESPAWN_LIMIT_MS && stillRevealed);
    send({t: 'demo.activity', kind: 'short', on: false});
    await waitConcealed(run);
}

async function tabbarAndFillSteps(run) {
    run.moveAway();
    send({t: 'reveal', on: true, reason: 'key'});
    await run.sleep(450);
    send({t: 'open', reason: 'key'});
    await run.waitFor(() => P.session()?.debugState?.state?.view === 'home', 'open home for tabbar', 2000);
    await run.sleep(500);

    await verifyDynamicHomeAndDrag(run);

    const barWidth = TABBAR_W + TABBAR_STEP;
    const barLeft = CENTER_X - barWidth / 2;
    const barRight = CENTER_X + barWidth / 2;
    const y = HOME_H + TABBAR_GAP + TABBAR_H / 2;
    run.check('tabbarClickRegionMatchesWidth',
        P.pickAt({dx: barLeft + 2, dy: y}) === 'notch' &&
        P.pickAt({dx: barRight - 2, dy: y}) === 'notch' &&
        P.pickAt({dx: barLeft - 3, dy: y}) !== 'notch' &&
        P.pickAt({dx: barRight + 3, dy: y}) !== 'notch');

    // Tab Nhắc chữ (index 4) đang mờ → bấm không đổi màn (Calendar & Tray nay đã sáng).
    const prompterX = barLeft + TABBAR_PAD_X + TABBAR_PILL_W + 3 * TABBAR_STEP + TABBAR_STEP / 2;
    await run.pointer.click(P.screenPoint({dx: prompterX, dy: y}));
    await run.sleep(250);
    run.check('dimmedTabDoesNotSwitch', P.session().debugState.state.view === 'home');

    // Bấm tab Demo → state đổi `demo`, cross-fade xong trong CONTENT_FADE_OUT_S + CONTENT_FADE_IN_S (+1 khung).
    const demoX = barLeft + TABBAR_PAD_X + TABBAR_PILL_W + 7 * TABBAR_STEP + TABBAR_STEP / 2;
    await run.pointer.click(P.screenPoint({dx: demoX, dy: y}));
    const clickUs = GLib.get_monotonic_time();
    await run.waitFor(() => P.session()?.debugState?.state?.view === 'demo', 'demo tab switch', 2000);
    const remainMs = Math.max(0, Math.round(CONTENT_FADE_BUDGET_MS - P.msSince(clickUs)));
    if (remainMs > 0)
        await run.sleep(remainMs);
    const midFadeRgb = await samplePoint(run, {dx: CENTER_X, dy: 88}, 'demo-fade-budget');
    await run.sleep(300);
    const settledRgb = await samplePoint(run, {dx: CENTER_X, dy: 88}, 'demo-fade-settled');
    run.timing('foundationTabCrossfade', {midFadeRgb, settledRgb});
    run.check('demoTabSwitchesView', P.session().debugState.state.view === 'demo');
    run.check('demoTabCrossfadeWithinBudget',
        rgbClose(midFadeRgb, BLUE) && rgbClose(settledRgb, BLUE) &&
        Math.abs(midFadeRgb[0] - settledRgb[0]) <= 8 &&
        Math.abs(midFadeRgb[1] - settledRgb[1]) <= 8 &&
        Math.abs(midFadeRgb[2] - settledRgb[2]) <= 8);

    // Bấm tab Home → quay lại `home`.
    const homeX = barLeft + TABBAR_PAD_X + TABBAR_STEP / 2;
    const demoY = DEMO_H + TABBAR_GAP + TABBAR_H / 2;
    await run.pointer.click(P.screenPoint({dx: homeX, dy: demoY}));
    run.pointer.moveTo(...P.screenPoint(P.BODY));
    await run.waitFor(() => P.session()?.debugState?.state?.view === 'home', 'home tab switch back', 2000);
    await run.sleep(500);
    run.check('homeTabSwitchesBack', P.session().debugState.state.view === 'home');

    // demo.fill cả 5 ô → Home mở rộng ra 1312 × 183, đủ 5 khối đúng toạ độ và 4 vạch chia không bị đè.
    for (const slot of DEFAULT_HOME_SLOTS)
        send({t: 'demo.fill', slot});
    await run.sleep(500);
    const homeOrigin = P.screenPoint({dx: (1380 - HOME_W_FULL) / 2, dy: 0});
    const pb = await capturePixbuf(run, homeOrigin[0], homeOrigin[1], HOME_W_FULL, HOME_H, 'home-5-slots');
    const slotSamples = {
        media: pixelAt(pb, 140, 80),
        timer: pixelAt(pb, 442, 80),
        mixer: pixelAt(pb, 710, 80),
        meters: pixelAt(pb, 924, 80),
        week: pixelAt(pb, 1172, 80),
    };
    const dividerSamples = [280, 603, 817, 1031].map(x => pixelAt(pb, x, 80));
    run.timing('foundationHomeSlots', {slotSamples, dividerSamples});
    run.check('demoFillFiveHomeSlots',
        rgbClose(slotSamples.media, ORANGE) &&
        rgbClose(slotSamples.timer, GREEN) &&
        rgbClose(slotSamples.mixer, BLUE) &&
        rgbClose(slotSamples.meters, MAGENTA) &&
        rgbClose(slotSamples.week, CYAN) &&
        dividerSamples.every(isDividerGrey));

    for (const slot of DEFAULT_HOME_SLOTS)
        send({t: 'demo.fill', slot, on: false});
    await run.sleep(500);
    send({t: 'close', reason: 'key'});
    run.moveAway();
    await run.sleep(500);
    send({t: 'reveal', on: false, reason: 'key'});
    await run.sleep(500);
}

/** Kiểm Home tự co khít theo 3 ô đang bật (708 px) và hỗ trợ kéo-thả đổi chỗ / kéo ra ngoài để ẩn. */
async function verifyDynamicHomeAndDrag(run) {
    const settings = Main.extensionManager.lookup(P.PRODUCT)?.stateObj?.getSettings?.() ?? null;
    if (!settings) {
        run.check('homeShrinksToActiveSlots', false);
        run.check('homeDragReorderAndDragOutRemove', false);
        return;
    }

    settings.set_strv('home-slots', DEFAULT_HOME_SLOTS);
    await run.sleep(500);
    // Đưa chuột vào thân Home để không tự đóng trong lúc thử kéo-thả.
    run.pointer.moveTo(...P.screenPoint(P.BODY));
    await run.sleep(100);

    // Đủ 5 ô thật (1312 × 183 px → dx = 34..1346).
    const fullFiveOk =
        P.pickAt({dx: 50, dy: 90}) === 'notch' &&
        P.pickAt({dx: 1330, dy: 90}) === 'notch' &&
        P.pickAt({dx: 15, dy: 90}) !== 'notch' &&
        P.pickAt({dx: 1365, dy: 90}) !== 'notch';

    // Co xuống 3 ô (Media 280 + Mixer 213 + Meters 213 + 2 vạch 1 = 708 px → dx = 336..1044).
    settings.set_strv('home-slots', ['media', 'mixer', 'meters']);
    await run.sleep(500);
    const shrunkOk =
        P.pickAt({dx: 350, dy: 90}) === 'notch' &&
        P.pickAt({dx: 1030, dy: 90}) === 'notch' &&
        P.pickAt({dx: 200, dy: 90}) !== 'notch' &&
        P.pickAt({dx: 1180, dy: 90}) !== 'notch';
    run.check('homeShrinksToActiveSlots', fullFiveOk && shrunkOk);

    try {
        // 1. Kéo thanh nắm đầu ô Meters (dx=831+106, dy=16) sang trái qua Mixer (dx=617+40, dy=16).
        const start1 = P.screenPoint({dx: 831 + 106, dy: 16});
        const mid1 = P.screenPoint({dx: 740, dy: 16});
        const dest1 = P.screenPoint({dx: 617 + 40, dy: 16});
        run.pointer.moveTo(...start1);
        await run.sleep(40);
        run.pointer.button(true);
        await run.sleep(40);
        run.pointer.moveTo(...mid1);
        await run.sleep(30);
        run.pointer.moveTo(...dest1);
        await run.sleep(50);
        run.pointer.button(false);

        await run.waitFor(() => {
            const cur = settings.get_strv('home-slots');
            return cur.indexOf('meters') >= 0 && cur.indexOf('mixer') >= 0 &&
                cur.indexOf('meters') < cur.indexOf('mixer');
        }, 'kéo đổi thứ tự meters trước mixer', 2000);
        const reorderedSlots = settings.get_strv('home-slots');
        await run.sleep(150);

        // 2. Sau khi đổi chỗ, Mixer nằm ở ô phải cùng (dx=831+106); kéo thẳng xuống ngoài panel (dy=280) để ẩn.
        const start2 = P.screenPoint({dx: 831 + 106, dy: 16});
        const mid2 = P.screenPoint({dx: 831 + 106, dy: 120});
        const out2 = P.screenPoint({dx: 831 + 106, dy: 280});
        run.pointer.moveTo(...start2);
        await run.sleep(40);
        run.pointer.button(true);
        await run.sleep(40);
        run.pointer.moveTo(...mid2);
        await run.sleep(30);
        run.pointer.moveTo(...out2);
        await run.sleep(50);
        run.pointer.button(false);
        run.pointer.moveTo(...P.screenPoint(P.BODY));

        await run.waitFor(
            () => !settings.get_strv('home-slots').includes('mixer'),
            'kéo ra ngoài gỡ mixer khỏi home-slots',
            2000,
        );
        await run.sleep(500);

        // Còn 2 ô Media + Meters = 494 px → dx = 443..937.
        const afterRemoveSlots = settings.get_strv('home-slots');
        const shrunkAfterDragOut =
            P.pickAt({dx: 360, dy: 90}) !== 'notch' &&
            P.pickAt({dx: 460, dy: 90}) === 'notch';
        run.timing('foundationHomeDrag', {reorderedSlots, afterRemoveSlots, shrunkAfterDragOut});
        run.check('homeDragReorderAndDragOutRemove',
            !afterRemoveSlots.includes('mixer') && shrunkAfterDragOut);
    } finally {
        settings.set_strv('home-slots', DEFAULT_HOME_SLOTS);
        await run.sleep(500);
    }
}

/** @param {object} run Chạy khi không có NUSA_DEMO (kiểm không có tab demo và demo.* bị bỏ qua) */
export async function noDemoSteps(run) {
    run.moveAway();
    send({t: 'reveal', on: true, reason: 'key'});
    await run.sleep(450);
    send({t: 'open', reason: 'key'});
    await run.waitFor(() => P.session()?.debugState?.state?.view === 'home', 'open home without demo', 2000);
    await run.sleep(500);

    await verifyDynamicHomeAndDrag(run);

    const barLeft = CENTER_X - TABBAR_W / 2;
    const barRight = CENTER_X + TABBAR_W / 2;
    const y = HOME_H + TABBAR_GAP + TABBAR_H / 2;
    run.check('noDemoTabbarWidthScaled',
        P.pickAt({dx: barLeft + 2, dy: y}) === 'notch' &&
        P.pickAt({dx: barRight - 2, dy: y}) === 'notch' &&
        P.pickAt({dx: barLeft - 3, dy: y}) !== 'notch' &&
        P.pickAt({dx: barRight + 3, dy: y}) !== 'notch');

    // Tab Nhắc chữ (index 4) đang mờ → bấm không đổi màn (Calendar & Tray nay đã sáng).
    const prompterX = barLeft + TABBAR_PAD_X + TABBAR_PILL_W + 3 * TABBAR_STEP + TABBAR_STEP / 2;
    await run.pointer.click(P.screenPoint({dx: prompterX, dy: y}));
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
