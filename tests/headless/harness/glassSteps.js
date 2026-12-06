// Kính (T6, quyết định 9, ràng buộc S12): không hiện khi đang chuyển động, fade-in khi đứng yên,
// ẩn ngay khi đóng, khớp dải client báo. Kèm A/B CPU gnome-shell có/không kính.

import GdkPixbuf from 'gi://GdkPixbuf';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {PlainClient} from './plainClient.js';
import * as P from './probes.js';

const MOTION_MS = 400; // MOTION_DURATION_S trong metrics.rs
const FADE_IN_MS = 120; // GLASS_FADE_IN_MS trong extension/glass.js
const SAMPLE_MS = 4;
const CYCLE_HALF_MS = 900;
const AB_CYCLES = 10;
const REST_MS = 8000;
const CLK_TCK = 100;
// Kính phải làm chữ phía sau mờ đi rõ: độ lệch chuẩn độ sáng còn dưới 60% so với khi không blur.
const BLUR_CONTRAST_RATIO = 0.6;

/** @param {object} run Run trong extension.js */
export async function glassSteps(run) {
    setGlassSetting(true);
    run.moveAway();
    send({t: 'reveal', on: true, reason: 'key'});
    await run.sleep(MOTION_MS + 200);

    const opening = await sampleGlass(run, () => send({t: 'open', reason: 'key'}), MOTION_MS + FADE_IN_MS + 400);
    const probe = await run.probe('04-glass-at-rest');
    const glassActor = P.session().glassActor;
    const glassPiece = glassActor?.get_first_child();
    const winActor = P.notchWindow()?.get_compositor_private();
    run.timing('glassOpen', opening);
    run.check('glassHiddenWhileMoving', opening.firstVisibleMs !== null && opening.firstVisibleMs >= MOTION_MS - 50);
    run.check('glassFadesInAfterRest', opening.fullOpacityMs !== null &&
        opening.fullOpacityMs - opening.firstVisibleMs >= FADE_IN_MS - 40 &&
        opening.fullOpacityMs - opening.firstVisibleMs <= FADE_IN_MS + 120);
    run.check('glassMatchesReportedBand', matchesBand(probe.lastGlass));
    run.check('glassSinglePieceNoOverhang', Boolean(
        glassActor &&
        glassActor.get_n_children() === 1 &&
        glassPiece &&
        winActor &&
        probe.lastGlass &&
        glassPiece.y + glassPiece.height <= Math.round(winActor.y + probe.lastGlass[1] + probe.lastGlass[3])
    ));

    const closing = await sampleGlass(run, () => send({t: 'close', reason: 'key'}), 200);
    run.timing('glassClose', closing);
    run.check('glassHiddenAtCloseStart', closing.lastVisibleMs === null || closing.lastVisibleMs <= 20);

    const contrast = await blurContrast(run);
    run.timing('glassBlurContrast', contrast);
    run.check('glassBlursBackground', contrast.withGlass < contrast.withoutGlass * BLUR_CONTRAST_RATIO);
    run.check('glassCornerClippedCleanly',
        contrast.outsideWithGlass >= contrast.outsideWithoutGlass * 0.85 &&
        Math.abs(contrast.outsideMeanWithGlass - contrast.outsideMeanWithoutGlass) <= 2);
    run.check('glassSettingOffSkipsBlur', contrast.offHidesGlass);

    // ABBA ABBA để bù trôi theo thời gian; lấy trung vị vì một block có thể dính GC của gjs.
    const blocks = [];
    for (const isGlass of [true, false, false, true, true, false, false, true]) {
        setGlassSetting(isGlass);
        blocks.push({isGlass, ...await cpuOverCycles(run)});
    }
    const medianOf = values => {
        const sorted = [...values].sort((a, b) => a - b);
        const mid = sorted.length / 2;
        return Math.round((sorted[mid - 1] + sorted[mid]) / 2 * 100) / 100;
    };
    const median = isGlass => medianOf(blocks.filter(b => b.isGlass === isGlass).map(b => b.shellCpu));
    const pairedDeltas = [[0, 1], [3, 2], [4, 5], [7, 6]].map(
        ([tIdx, fIdx]) => Math.round((blocks[tIdx].shellCpu - blocks[fIdx].shellCpu) * 100) / 100);
    const ab = {
        withGlass: median(true),
        withoutGlass: median(false),
        pairedDelta: medianOf(pairedDeltas),
        pairedDeltas,
        blocks,
    };
    run.timing('glassCpuAB', ab);
    run.check('glassCpuWithinOnePoint', ab.pairedDelta <= 1);

    const rest = [];
    for (const isGlass of [true, false]) {
        setGlassSetting(isGlass);
        rest.push({isGlass, ...await cpuAtRest(run)});
    }
    run.timing('glassCpuAtRest', rest);

    setGlassSetting(true);
    send({t: 'reveal', on: false, reason: 'key'});
    await run.sleep(MOTION_MS + 200);
}

function send(msg) {
    if (!P.session()?.notchClient?.send(msg))
        throw new Error(`could not send ${msg.t}`);
}

function setGlassSetting(isOn) {
    Main.extensionManager.lookup(P.PRODUCT).stateObj.getSettings().set_boolean('glass', isOn);
}

// Gọi `act` rồi lấy mẫu kính mỗi 4 ms: lần đầu hiện, lần đầu đủ đục, lần cuối còn hiện.
function sampleGlass(run, act, durationMs) {
    const glass = P.session().glassActor;
    const startUs = GLib.get_monotonic_time();
    const result = {firstVisibleMs: null, fullOpacityMs: null, lastVisibleMs: null};
    act();
    return new Promise(resolve => {
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, SAMPLE_MS, () => {
            const ms = P.msSince(startUs);
            const isShown = glass.visible && glass.opacity > 0;
            if (isShown) {
                result.firstVisibleMs ??= ms;
                result.lastVisibleMs = ms;
            }
            if (isShown && glass.opacity === 255)
                result.fullOpacityMs ??= ms;
            if (ms < durationMs)
                return GLib.SOURCE_CONTINUE;
            resolve(result);
            return GLib.SOURCE_REMOVE;
        });
    });
}

// Mảnh thân (con đầu) phải nằm đúng ở góc trên trái của dải, cùng bề ngang.
function matchesBand(rect) {
    const glass = P.session().glassActor;
    const windowActor = P.notchWindow()?.get_compositor_private();
    if (!rect || !windowActor || !glass.visible)
        return false;
    const body = glass.get_first_child();
    const [x, y, w] = rect;
    return body.visible && body.x === Math.round(windowActor.x + x) &&
        body.y === Math.round(windowActor.y + y) && body.width === Math.round(w);
}

// Đặt cửa sổ kín chữ sau notch, đo độ tương phản ở nửa dưới dải kính (chỗ client tô mờ nhất)
// và ở góc ngoài đường bo tròn (đảm bảo clip không tràn ra ngoài góc) khi có và không có blur.
async function blurContrast(run) {
    const plain = new PlainClient(GLib.build_filenamev([run.harnessDir, 'plainWindow.py']), ['--text']);
    try {
        await run.waitFor(() => plain.isShown(), 'text window');
        await run.sleep(500);
        const measure = async () => {
            send({t: 'open', reason: 'key'});
            await run.sleep(MOTION_MS + FADE_IN_MS + 300);
            const stats = await bandAndCornerContrast(run);
            const isGlassShown = P.session().glassActor.visible;
            send({t: 'close', reason: 'key'});
            await run.sleep(MOTION_MS + 200);
            return {...stats, isGlassShown};
        };
        setGlassSetting(true);
        const on = await measure();
        setGlassSetting(false);
        const off = await measure();
        setGlassSetting(true);
        return {
            withGlass: on.band,
            withoutGlass: off.band,
            outsideWithGlass: on.outsideCorner,
            outsideWithoutGlass: off.outsideCorner,
            outsideMeanWithGlass: on.outsideMean,
            outsideMeanWithoutGlass: off.outsideMean,
            offHidesGlass: on.isGlassShown && !off.isGlassShown,
        };
    } finally {
        plain.destroy();
    }
}

async function bandAndCornerContrast(run) {
    const rect = P.session().lastGlass;
    const windowActor = P.notchWindow()?.get_compositor_private();
    if (!rect || !windowActor)
        return {band: null, outsideCorner: null, outsideMean: null};
    const [x, y, w, h, r] = rect;
    const bandStats = await areaLuminanceStats(run, 'glass-band', {
        x: Math.round(windowActor.x + x + r),
        y: Math.round(windowActor.y + y + h * 0.55),
        w: Math.round(w - 2 * r),
        h: Math.round(h * 0.45 - r * 0.3),
    });
    const outsideStats = await areaLuminanceStats(run, 'glass-corner-outside', {
        x: Math.round(windowActor.x + x + 1),
        y: Math.round(windowActor.y + y + h - 12),
        w: 3,
        h: 11,
    });
    return {
        band: bandStats.stddev,
        outsideCorner: outsideStats.stddev,
        outsideMean: outsideStats.mean,
    };
}

async function areaLuminanceStats(run, tag, area) {
    const path = GLib.build_filenamev([run.outDir, `${tag}-${GLib.get_monotonic_time()}.png`]);
    const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot_area(area.x, area.y, area.w, area.h, stream);
    stream.close(null);
    const pixbuf = GdkPixbuf.Pixbuf.new_from_file(path);
    const pixels = pixbuf.get_pixels();
    const [stride, channels] = [pixbuf.get_rowstride(), pixbuf.get_n_channels()];
    let [sum, sumSq, n] = [0, 0, 0];
    for (let row = 0; row < pixbuf.get_height(); row++) {
        for (let col = 0; col < pixbuf.get_width(); col++) {
            const i = row * stride + col * channels;
            const lum = 0.2126 * pixels[i] + 0.7152 * pixels[i + 1] + 0.0722 * pixels[i + 2];
            sum += lum;
            sumSq += lum * lum;
            n++;
        }
    }
    const mean = sum / n;
    return {
        stddev: Math.round(Math.sqrt(Math.max(0, sumSq / n - mean * mean)) * 100) / 100,
        mean: Math.round(mean * 100) / 100,
    };
}

async function cpuOverCycles(run) {
    return measureCpu(async () => {
        for (let i = 0; i < AB_CYCLES; i++) {
            send({t: 'open', reason: 'key'});
            await run.sleep(CYCLE_HALF_MS);
            send({t: 'close', reason: 'key'});
            await run.sleep(CYCLE_HALF_MS);
        }
    });
}

/** Mở rồi giữ yên: kính đứng yên có tốn gì không (S12 đo trên phiên thật: không). */
async function cpuAtRest(run) {
    send({t: 'open', reason: 'key'});
    await run.sleep(MOTION_MS + FADE_IN_MS + 300);
    const result = await measureCpu(() => run.sleep(REST_MS));
    send({t: 'close', reason: 'key'});
    await run.sleep(MOTION_MS + 200);
    return result;
}

// CPU của tiến trình gnome-shell (chính tiến trình đang chạy harness) và số khung stage đã vẽ.
async function measureCpu(body) {
    let frames = 0;
    const paintId = global.stage.connect('after-paint', () => frames++);
    const startTicks = shellTicks();
    const startUs = GLib.get_monotonic_time();
    try {
        await body();
    } finally {
        global.stage.disconnect(paintId);
    }
    const wallMs = P.msSince(startUs);
    const cpuMs = (shellTicks() - startTicks) * 1000 / CLK_TCK;
    return {wallMs, frames, shellCpu: Math.round(cpuMs / wallMs * 10000) / 100};
}

function shellTicks() {
    const [, bytes] = GLib.file_get_contents('/proc/self/stat');
    const fields = new TextDecoder().decode(bytes).split(') ')[1].split(' ');
    // Sau "comm)": field 3 là state ở index 0, utime (14) ở index 11, stime (15) ở index 12.
    return Number(fields[11]) + Number(fields[12]);
}
