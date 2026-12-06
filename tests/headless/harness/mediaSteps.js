// Kịch bản headless của Mốc 2 (Media / MPRIS, T11). Mỗi phần tử của `steps` là `async run => { ... }`.
// Thực hiện đầy đủ 11 check ở `docs/milestone-2-plan.md` Ghi chú T11 và dọn sạch trước `systemSteps`/`glassSteps`.

import Clutter from 'gi://Clutter';
import GdkPixbuf from 'gi://GdkPixbuf';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {FakeMprisPlayer} from './mediaFakePlayer.js';
import {PlainClient} from './plainClient.js';
import * as P from './probes.js';

const HIDE_DELAY_MS = 1000;
const HIDE_MIN_MS = 950;
const HIDE_MAX_MS = 1150;
const RESPAWN_LIMIT_MS = 2000;
const TRACK_LENGTH_MS = 200000;

// Toạ độ surface 1380 × 528 (layout.rs, tỷ lệ 1,25×):
// - Home 5 ô đang bật rộng 1312 × 183 bắt đầu ở dx = 34; ô Media rộng 280, ảnh bìa 106 × 106 tại (15..121, 47.5..153.5).
const CENTER_X = 690;
const COLLAPSED_W = 290;
const COLLAPSED_H = 43;
const HOME_ORIGIN_X = (1380 - 1312) / 2;
const HOME_MEDIA_ART = {dx: HOME_ORIGIN_X + 68, dy: 100};
// - Màn Music 456 × 241 căn giữa: dx = (1380 - 456) / 2 = 462, dy = 0.
const MUSIC_ORIGIN_X = (1380 - 456) / 2;
const MUSIC_PLAY_PAUSE = {dx: MUSIC_ORIGIN_X + 260, dy: 191.25};
const MUSIC_NEXT = {dx: MUSIC_ORIGIN_X + 351.25, dy: 191.25};
const MUSIC_PREV = {dx: MUSIC_ORIGIN_X + 168.75, dy: 191.25};
// Thanh tiến độ: x = 60..394 (w = 334), cy = 143.125 → giữa thanh ở 50%.
const MUSIC_SEEK_HALF = {dx: MUSIC_ORIGIN_X + 60 + 334 * 0.5, dy: 143.125};

function send(msg) {
    if (!P.session()?.notchClient?.send(msg))
        throw new Error(`không gửi được tin ${msg.t}`);
}

function mediaFeature() {
    return P.session()?.feature('media') ?? null;
}

function latestMedia() {
    return mediaFeature()?.latest() ?? null;
}

function waitFast(predicate, timeoutMs, pollMs = 2) {
    const startUs = GLib.get_monotonic_time();
    return new Promise(resolve => {
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, pollMs, () => {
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
    await run.waitFor(
        () => !P.session()?.debugState?.reveal?.revealed && P.pickAt(P.PILL) !== 'notch',
        'notch ẩn hẳn trước bước media',
        4000,
    );
}

async function samplePoint(run, point, tag) {
    const at = P.screenPoint(point);
    if (!at)
        return null;
    const path = GLib.build_filenamev([run.outDir, `media-${tag}-${GLib.get_monotonic_time()}.png`]);
    const stream = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
    await new Shell.Screenshot().screenshot_area(Math.round(at[0]) - 2, Math.round(at[1]) - 2, 5, 5, stream);
    stream.close(null);
    const pb = GdkPixbuf.Pixbuf.new_from_file(path);
    const pixels = pb.get_pixels();
    const i = 2 * pb.get_rowstride() + 2 * pb.get_n_channels();
    return [pixels[i], pixels[i + 1], pixels[i + 2]];
}

async function sampleCollapsedArtAndWave(run, tag) {
    const dock = P.session().debugState.dock;
    const cw = dock ? dock.w : COLLAPSED_W;
    const ch = dock ? dock.h : COLLAPSED_H;
    const art = await samplePoint(run, {dx: CENTER_X - cw / 2 + ch / 2, dy: ch / 2}, `${tag}-art`);
    const wave = await samplePoint(run, {dx: CENTER_X + cw / 2 - 24, dy: ch / 2}, `${tag}-wave`);
    return {art, wave};
}

/** Đặt lại `last_view` về `'home'` và đóng notch sạch trước `systemSteps` / `glassSteps`. */
async function resetLastViewToHome(run) {
    run.moveAway();
    send({t: 'reveal', on: true, reason: 'key'});
    await run.sleep(350);
    send({t: 'open', reason: 'key'});
    await run.waitFor(() => P.session()?.debugState?.state?.expanded === true, 'mở notch để reset view', 2000);
    await run.sleep(350);

    const view = P.session()?.debugState?.state?.view;
    if (view !== 'home') {
        const hasDemo = GLib.getenv('NUSA_DEMO') === '1';
        const barWidth = hasDemo ? 302.5 + 33.125 : 302.5;
        const barLeft = CENTER_X - barWidth / 2;
        const homeX = barLeft + 6.25 + 33.125 / 2;
        // Đang ở `music` (241) hoặc màn khác: tính toạ độ Y thanh tab theo màn hiện tại.
        const panelHeight = view === 'music' ? 241 : 183;
        const tabY = panelHeight + 12.5 + 33.75 / 2;
        await run.pointer.click(P.screenPoint({dx: homeX, dy: tabY}));
        await run.waitFor(() => P.session()?.debugState?.state?.view === 'home', 'chuyển lại tab Chính', 2000);
        await run.sleep(400);
    }

    send({t: 'close', reason: 'key'});
    run.moveAway();
    await run.sleep(450);
    send({t: 'reveal', on: false, reason: 'key'});
    await waitConcealed(run);
}

function getSettings() {
    return Main.extensionManager.lookup(P.PRODUCT)?.stateObj?.getSettings?.() ?? null;
}

export const steps = [
    async function runMediaSteps(run) {
        let player1 = null;
        let player2 = null;
        const settings = getSettings();
        const origHoverExpand = settings?.get_boolean('hover-expand') ?? true;

        try {
            run.moveAway();
            if (P.session().debugState.isAutohidePanel) {
                await run.waitFor(() => P.session().debugState.dock === null, 'panel ẩn trước mediaSteps', 5000)
                    .catch(() => {});
            }
            await waitConcealed(run);
            await run.sleep(550);

            // 1. Player giả Playing → giữ ẩn mặc định; chủ động hiện bằng con trỏ thấy ảnh bìa và sóng nhạc.
            player1 = new FakeMprisPlayer({
                instance: 'nusatest',
                title: 'Media Test One',
                artist: 'Nusa Tester',
                album: 'Milestone Two',
                lengthMs: TRACK_LENGTH_MS,
                positionMs: 10000,
                status: 'Playing',
            });
            await player1.start();

            await run.waitFor(
                () => latestMedia()?.player?.includes('nusatest') &&
                    latestMedia()?.status === 'playing' &&
                    Boolean(latestMedia()?.art) &&
                    P.session()?.debugState?.reveal?.activityKind === 'long',
                'extension nhận media.state Playing (activityKind=long)',
                3000,
            );
            await run.sleep(350);
            const hiddenByDefault = !P.session().debugState.reveal.revealed &&
                P.pickAt(P.PILL) !== 'notch' &&
                P.session().debugState.reveal.activity === false;

            const hoverThenMoveAway = async tag => {
                run.pointer.moveTo(run.centerX(), P.monitor().y + 120);
                await run.sleep(25);
                run.pointer.moveTo(...P.screenPoint(P.PILL));
                await run.waitFor(
                    () => P.session()?.debugState?.reveal?.hovered === true,
                    `hovered true on collapsed pill (${tag})`,
                    400,
                );
                run.moveAway();
                await run.waitFor(
                    () => !P.session()?.debugState?.reveal?.hovered,
                    `hovered false after moveAway (${tag})`,
                    400,
                );
            };

            const revealPick = await run.revealByPointer();
            await hoverThenMoveAway('playing');
            const leavePlayingUs = GLib.get_monotonic_time();
            await run.sleep(250);
            const collapsedSample = await sampleCollapsedArtAndWave(run, 'playing');
            run.timing('mediaPlayingReveal', {
                hiddenByDefault,
                revealPick,
                latest: {player: latestMedia()?.player, status: latestMedia()?.status, hasArt: Boolean(latestMedia()?.art)},
                collapsedSample,
            });
            run.check('mediaPlayingRevealsCollapsed',
                hiddenByDefault &&
                revealPick.ok &&
                latestMedia()?.status === 'playing' &&
                Boolean(latestMedia()?.art));

            // 2. Rời con trỏ khi Playing (và cả Paused) → ẩn sau hide-delay (~1000 ms).
            const playingHide = await waitFast(() => !P.session()?.debugState?.reveal?.revealed, HIDE_DELAY_MS + 1000);
            const playingHideMs = P.msSince(leavePlayingUs);
            const playingPickGone = await run.waitPick(P.PILL, false, 400);

            player1.setPlaybackStatus('Paused');
            await run.waitFor(() => latestMedia()?.status === 'paused', 'extension nhận status paused', 1500);
            await run.sleep(600);
            await run.revealByPointer();
            await hoverThenMoveAway('paused');
            const leavePausedUs = GLib.get_monotonic_time();
            const pauseHide = await waitFast(() => !P.session()?.debugState?.reveal?.revealed, HIDE_DELAY_MS + 1000);
            const pauseHideMs = P.msSince(leavePausedUs);
            const pausePickGone = await run.waitPick(P.PILL, false, 400);
            run.timing('mediaPausedHideMs', {playingHideMs, pauseHideMs});
            run.check('mediaPausedHidesAfterDelay',
                playingHide.ok &&
                playingPickGone.ok &&
                playingHideMs >= HIDE_MIN_MS &&
                playingHideMs <= HIDE_MAX_MS + 200 &&
                pauseHide.ok &&
                pausePickGone.ok &&
                pauseHideMs >= HIDE_MIN_MS &&
                pauseHideMs <= HIDE_MAX_MS + 200 &&
                P.session().debugState.reveal.activity === false);

            // 3. Đổi bài liên tiếp (Stopped 300 ms → Playing) khi đang chủ động mở thu gọn → giữ nguyên hiển thị và cập nhật title mới.
            await run.sleep(600);
            settings?.set_boolean('hover-expand', false);
            player1.setPlaybackStatus('Playing');
            await run.waitFor(() => latestMedia()?.status === 'playing', 'bật lại Playing trước test đổi bài', 2500);
            await run.revealByPointer();
            await run.sleep(300);

            let stayedRevealed = true;
            const watchId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 20, () => {
                if (!P.session()?.debugState?.reveal?.revealed || P.pickAt(P.PILL) !== 'notch')
                    stayedRevealed = false;
                return GLib.SOURCE_CONTINUE;
            });
            try {
                player1.setPlaybackStatus('Stopped');
                await run.sleep(300);
                player1.setTrack({
                    trackId: '/org/mpris/MediaPlayer2/Track/2',
                    title: 'Rapid Track Two',
                    artist: 'Artist Two',
                    lengthMs: TRACK_LENGTH_MS,
                    positionMs: 0,
                    status: 'Playing',
                });
                await run.waitFor(() => latestMedia()?.title === 'Rapid Track Two', 'cập nhật tên bài mới', 2500);
                await run.sleep(250);
            } finally {
                GLib.source_remove(watchId);
            }
            run.check('mediaRapidTrackChangeStaysRevealed',
                stayedRevealed &&
                latestMedia()?.title === 'Rapid Track Two' &&
                latestMedia()?.status === 'playing' &&
                P.session().debugState.reveal.revealed === true);
            run.moveAway();
            await waitConcealed(run);
            settings?.set_boolean('hover-expand', origHoverExpand);

            // 4. Player thoát khỏi bus khi đang mở thu gọn → ẩn sau hide-delay và media.state có player: null.
            await run.sleep(600);
            await run.revealByPointer();
            run.moveAway();
            player1.destroy();
            player1 = null;
            const vanishHide = await waitFast(() => !P.session()?.debugState?.reveal?.revealed, HIDE_DELAY_MS + 1200);
            const vanishPickGone = await run.waitPick(P.PILL, false, 400);
            await run.waitFor(() => latestMedia()?.player === null, 'media.state player về null', 2500);
            run.timing('mediaVanishHideMs', vanishHide.ms);
            run.check('mediaPlayerVanishHidesAndClearsState',
                vanishHide.ok &&
                vanishPickGone.ok &&
                P.session().debugState.reveal.activity === false &&
                latestMedia()?.player === null);

            // 5. Hai player tuân thủ Q1: nusatest2 Playing đè nusatest; pause nusatest2 giữ nusatest2;
            //    thoát nusatest2 rơi về nusatest.
            player1 = new FakeMprisPlayer({
                instance: 'nusatest',
                title: 'Player One Song',
                artist: 'Artist One',
                lengthMs: TRACK_LENGTH_MS,
                positionMs: 15000,
                status: 'Playing',
            });
            await player1.start();
            await run.waitFor(
                () => latestMedia()?.player?.includes('nusatest') && !latestMedia()?.player?.includes('nusatest2'),
                'player1 thành player chính',
                2500,
            );

            player2 = new FakeMprisPlayer({
                instance: 'nusatest2',
                title: 'Player Two Song',
                artist: 'Artist Two',
                lengthMs: TRACK_LENGTH_MS,
                positionMs: 20000,
                status: 'Playing',
                artRgba: 0x3ddc84ff,
            });
            await player2.start();
            await run.waitFor(
                () => latestMedia()?.player?.includes('nusatest2') && latestMedia()?.title === 'Player Two Song',
                'player2 Playing đè player1',
                2500,
            );

            // Đưa player1 về Paused trước khi pause player2 để mọi diễn giải Q1 đều giữ player2 làm chính.
            player1.setPlaybackStatus('Paused');
            await run.sleep(150);
            player2.setPlaybackStatus('Paused');
            await run.waitFor(
                () => latestMedia()?.player?.includes('nusatest2') && latestMedia()?.status === 'paused',
                'pause player2 vẫn giữ player2 làm chính',
                2000,
            );
            await run.sleep(200);
            const keptPrimary2OnPause = Boolean(latestMedia()?.player?.includes('nusatest2')) &&
                latestMedia()?.status === 'paused';

            player2.destroy();
            player2 = null;
            await run.waitFor(
                () => latestMedia()?.player?.includes('nusatest') && !latestMedia()?.player?.includes('nusatest2'),
                'player2 thoát thì rơi về player1',
                2500,
            );
            const fellBackToPlayer1 = Boolean(latestMedia()?.player?.includes('nusatest')) &&
                latestMedia()?.title === 'Player One Song';
            run.check('mediaTwoPlayersFollowQ1', keptPrimary2OnPause && fellBackToPlayer1);

            // 6. Chủ động hiện notch và mở Home → bấm ảnh bìa ô Media → view === 'music'.
            player1.setPlaybackStatus('Playing');
            await run.waitFor(() => latestMedia()?.status === 'playing', 'player1 Playing trước khi mở Home', 2500);
            await run.sleep(600);
            await run.revealByPointer();
            await run.sleep(200);

            send({t: 'open', reason: 'key'});
            await run.waitFor(() => P.session()?.debugState?.state?.view === 'home', 'mở màn home', 2000);
            await run.sleep(450);

            await run.pointer.click(P.screenPoint(HOME_MEDIA_ART));
            await run.waitFor(() => P.session()?.debugState?.state?.view === 'music', 'bấm ảnh bìa mở màn music', 2000);
            // Đưa con trỏ vào vùng giao nhau của Home và Music (`P.BODY`) trước khi rời vùng input mới để huỷ leave_timer.
            run.pointer.moveTo(...P.screenPoint(P.BODY));
            await run.waitPick(MUSIC_PLAY_PAUSE, true, 1000);
            await run.sleep(450);
            run.check('mediaHomeSlotArtOpensMusicView', P.session().debugState.state.view === 'music');

            // 7. Trên màn Music → bấm Play/Pause, Next, Prev, Seek bar → player giả nhận lệnh và SetPosition ±1 s.
            player1.clearCommands();
            await run.pointer.click(P.screenPoint(MUSIC_PLAY_PAUSE));
            await run.waitFor(() => player1.commands.some(c => c.method === 'PlayPause'), 'nhận PlayPause', 2000);

            await run.pointer.click(P.screenPoint(MUSIC_NEXT));
            await run.waitFor(() => player1.commands.some(c => c.method === 'Next'), 'nhận Next', 2000);

            await run.pointer.click(P.screenPoint(MUSIC_PREV));
            await run.waitFor(() => player1.commands.some(c => c.method === 'Previous'), 'nhận Previous', 2000);

            await run.pointer.click(P.screenPoint(MUSIC_SEEK_HALF));
            await run.waitFor(() => player1.commands.some(c => c.method === 'SetPosition'), 'nhận SetPosition', 2000);

            const seekCmd = player1.commands.find(c => c.method === 'SetPosition');
            const expectedSeekMs = TRACK_LENGTH_MS * 0.5;
            const seekAccurate = Boolean(seekCmd) && Math.abs(seekCmd.positionMs - expectedSeekMs) <= 1000;
            run.timing('mediaMusicViewSeek', {seekCmd, expectedSeekMs});
            run.check('mediaMusicViewControlsAndSeek',
                player1.commands.some(c => c.method === 'PlayPause') &&
                player1.commands.some(c => c.method === 'Next') &&
                player1.commands.some(c => c.method === 'Previous') &&
                seekAccurate);

            // Đóng panel về dạng thu gọn và giữ mở thu gọn để kiểm cuộn chuyển bài.
            settings?.set_boolean('hover-expand', false);
            player1.setPlaybackStatus('Playing');
            send({t: 'close', reason: 'key'});
            await run.waitFor(() => P.session()?.debugState?.state?.view === 'collapsed', 'đóng về collapsed', 2000);
            await run.sleep(350);

            // 8. Cuộn trên vùng media của notch thu gọn → nhận 1 lệnh Next, lần cuộn thứ hai trong 600 ms bị khoá.
            player1.clearCommands();
            const dock = P.session().debugState.dock;
            const cw = dock ? dock.w : COLLAPSED_W;
            const ch = dock ? dock.h : COLLAPSED_H;
            run.pointer.moveTo(...P.screenPoint({dx: CENTER_X - cw / 2 + ch / 2, dy: ch / 2}));
            await run.sleep(100);
            run.pointer._device.notify_discrete_scroll(
                GLib.get_monotonic_time(),
                Clutter.ScrollDirection.DOWN,
                Clutter.ScrollSource.WHEEL,
            );
            await run.waitFor(() => player1.commands.some(c => c.method === 'Next'), 'cuộn nhận Next lần 1', 1500);
            await run.sleep(120);
            run.pointer._device.notify_discrete_scroll(
                GLib.get_monotonic_time(),
                Clutter.ScrollDirection.DOWN,
                Clutter.ScrollSource.WHEEL,
            );
            await run.sleep(350);
            const scrollNextCount = player1.commands.filter(c => c.method === 'Next').length;
            run.moveAway();
            run.timing('mediaScrollNextCount', scrollNextCount);
            run.check('mediaScrollOnCollapsedNextWithCooldown', scrollNextCount === 1);
            await waitConcealed(run);
            settings?.set_boolean('hover-expand', origHoverExpand);

            // 9. Cửa sổ fullscreen ẩn notch; thoát fullscreen thì Playing vẫn giữ ẩn mặc định, chủ động hiện bằng con trỏ mới mở.
            await run.sleep(600);
            await run.revealByPointer();
            run.moveAway();
            const plain = new PlainClient(GLib.build_filenamev([run.harnessDir, 'plainWindow.py']));
            try {
                await run.waitFor(() => plain.isShown(), 'cửa sổ fullscreen thử media', 4000);
                plain.window.make_fullscreen();
                await run.waitFor(() => !P.layerActor().visible, 'layer ẩn khi fullscreen', 3000);
                await run.sleep(300);
                const blockedInFs = !P.layerActor().visible &&
                    !P.session().debugState.reveal.revealed &&
                    P.session().debugState.reveal.activityKind === 'long';

                plain.window.unmake_fullscreen();
                await run.waitFor(() => P.layerActor().visible, 'layer hiện lại sau fullscreen', 3000);
                await run.sleep(350);
                const stayedHiddenAfterFs = !P.session().debugState.reveal.revealed &&
                    P.pickAt(P.PILL) !== 'notch' &&
                    latestMedia()?.status === 'playing';
                const backAfterFs = await run.revealByPointer();
                run.moveAway();
                run.check('mediaFullscreenBlocksThenResumes',
                    blockedInFs &&
                    stayedHiddenAfterFs &&
                    backAfterFs.ok &&
                    P.session().debugState.reveal.revealed === true &&
                    latestMedia()?.status === 'playing');
            } finally {
                plain.destroy();
            }
            await waitConcealed(run);

            // 10. kill -9 tiến trình client khi đang Playing → respawn ≤ 2000 ms, đồng bộ latest(), giữ ẩn mặc định tới khi chủ động hiện.
            await run.sleep(600);
            const oldWindow = P.notchWindow();
            const killStartUs = GLib.get_monotonic_time();
            GLib.spawn_command_line_sync(`kill -9 ${P.session().notchClient.pid}`);
            const pinned = await waitFast(() => {
                const win = P.notchWindow();
                return win && win !== oldWindow && P.isPinned(win);
            }, 5000, 5);
            const respawnMs = P.msSince(killStartUs);
            await run.waitFor(
                () => latestMedia()?.player?.includes('nusatest') && latestMedia()?.status === 'playing',
                'đồng bộ lại media.state sau respawn',
                2000,
            );
            await run.sleep(400);
            const hiddenAfterRespawn = !P.session().debugState.reveal.revealed &&
                P.pickAt(P.PILL) !== 'notch';
            const respawnPick = await run.revealByPointer();
            run.moveAway();
            run.timing('mediaKillRespawnMs', respawnMs);
            run.check('mediaKillRespawnsAndRestores',
                pinned.ok &&
                respawnMs <= RESPAWN_LIMIT_MS &&
                hiddenAfterRespawn &&
                respawnPick.ok &&
                latestMedia()?.status === 'playing');
        } finally {
            settings?.set_boolean('hover-expand', origHoverExpand);
            // 11. Dọn sạch trước systemSteps / glassSteps: huỷ cả hai player giả, xoá ảnh tạm,
            //     chờ activity === false & notch ẩn hẳn, đặt lại last_view về 'home'.
            player2?.destroy();
            player2 = null;
            player1?.destroy();
            player1 = null;

            await run.waitFor(
                () => P.session()?.debugState?.reveal?.activity === false &&
                    !P.session()?.debugState?.reveal?.revealed &&
                    P.pickAt(P.PILL) !== 'notch' &&
                    latestMedia()?.player === null,
                'dọn sạch player giả và ẩn notch trước systemSteps',
                4000,
            ).catch(() => {});

            await resetLastViewToHome(run).catch(() => {});
        }
    },
];
