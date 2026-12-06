// Kịch bản kiểm thử headless cho Mốc 5 (Lock screen).
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const COLLAPSED_SIZE = {w: 290, h: 43};
const EXPANDED_SIZE = {w: 456, h: 196};
const computeTopCenterPosition = (monitor, width) => ({
    x: Math.round((monitor?.x ?? 0) + ((monitor?.width ?? 0) - width) / 2),
    y: monitor?.y ?? 0,
});

function findActor(root, name) {
    if (!root)
        return null;
    if (root.name === name)
        return root;
    for (const child of root.get_children?.() ?? []) {
        const hit = findActor(child, name);
        if (hit)
            return hit;
    }
    return null;
}

export const steps = [
    async run => {
        const session = run.session();
        const lockscreen = session?.feature?.('lockscreen') ?? null;
        run.check('lockscreenFeaturePresent', Boolean(lockscreen));
        if (!session || !lockscreen)
            return;

        const uiGroup = Main.layoutManager.uiGroup;
        const shieldGroup = Main.layoutManager.screenShieldGroup ?? null;
        const layer = uiGroup.get_children().find(c => c.name === 'nusaLockscreenLayer') ?? null;
        run.check('lockscreenLayerPresent', Boolean(layer));
        run.check('lockscreenLayerAboveShield', Boolean(
            layer && (!shieldGroup || uiGroup.get_children().indexOf(layer) > uiGroup.get_children().indexOf(shieldGroup)),
        ));
        if (!layer)
            return;

        const clickAt = async (x, y) => {
            await run.pointer.click([Math.round(x), Math.round(y)]);
            await run.sleep(60);
        };
        const clickActorCenter = async actor => {
            const [ax, ay] = actor.get_transformed_position();
            const [aw, ah] = actor.get_size();
            await clickAt(ax + aw / 2, ay + ah / 2);
        };

        const settings = session._settings ?? new Gio.Settings({
            schema_id: 'org.gnome.shell.extensions.nusa-island',
        });
        const origEnabled = settings.get_boolean('lockscreen-enabled');
        const origControls = settings.get_boolean('lockscreen-controls');

        const client = session.notchClient;
        const origSend = client.send.bind(client);
        const sentControls = [];
        const sentTimerCmds = [];
        client.send = msg => {
            if (msg?.t === 'media.control')
                sentControls.push(msg);
            if (msg?.t === 'calendar.timer_cmd')
                sentTimerCmds.push(msg);
            return origSend(msg);
        };

        let pushedUnlockMode = false;
        const playingMsg = {
            t: 'media.state',
            player: 'lockscreen.test_player',
            status: 'playing',
            title: 'Headless Lockscreen Track',
            artist: 'Test Artist',
            album: 'Test Album',
            art: null,
            length_ms: 200_000,
            position_ms: 40_000,
            at_ms: Math.floor(GLib.get_monotonic_time() / 1000),
            rate: 1.0,
            can: {play: true, pause: true, next: true, prev: true, seek: true, shuffle: false},
            shuffle: false,
        };

        try {
            // 1. Khi chưa khoá máy: nhận media.state nhưng widget vẫn ẩn và không tạo timer.
            session._onMessage(playingMsg);
            await run.sleep(80);
            const unlockedState = lockscreen.debugState();
            run.check('lockscreenHiddenWhileUnlocked',
                !unlockedState.visible && unlockedState.mode === 'hidden' && !unlockedState.hasTimer);

            // 2. Vào trạng thái khoá màn hình: ẩn notch GTK4, hiện thẻ thu gọn ở giữa mép trên.
            Main.sessionMode.pushMode('unlock-dialog');
            pushedUnlockMode = true;
            await run.waitFor(() => Main.sessionMode.isLocked, 'sessionMode.isLocked', 3000);
            await run.waitFor(() => lockscreen.debugState().visible, 'lockscreen visible on lock', 3000);

            const collapsedState = lockscreen.debugState();
            const monitor = Main.layoutManager.primaryMonitor;
            const expectedCollapsedPos = computeTopCenterPosition(monitor, COLLAPSED_SIZE.w);

            run.check('lockscreenHidesNotchLayer',
                !session.notchLayer.actor.visible && !session.debugState.visible);
            run.check('lockscreenCollapsedOnLock',
                collapsedState.visible &&
                collapsedState.mode === 'collapsed' &&
                collapsedState.width === COLLAPSED_SIZE.w &&
                collapsedState.height === COLLAPSED_SIZE.h &&
                !collapsedState.hasTimer);
            run.check('lockscreenCenteredTop',
                Math.abs(layer.x - expectedCollapsedPos.x) <= 1 &&
                Math.abs(layer.y - expectedCollapsedPos.y) <= 1);

            // 3. Bấm vào giữa thẻ thu gọn -> mở rộng (456 × 196) và bật timer 1000 ms khi đang phát.
            await clickAt(
                expectedCollapsedPos.x + COLLAPSED_SIZE.w / 2,
                expectedCollapsedPos.y + COLLAPSED_SIZE.h / 2,
            );
            await run.waitFor(() => lockscreen.debugState().mode === 'expanded', 'lockscreen expanded', 3000);
            const expandedState = lockscreen.debugState();
            run.check('lockscreenExpandsOnClick',
                expandedState.visible &&
                expandedState.mode === 'expanded' &&
                expandedState.width === EXPANDED_SIZE.w &&
                expandedState.height === EXPANDED_SIZE.h);
            run.check('lockscreenTimerRunsWhenPlaying', expandedState.hasTimer);

            // 4. Bấm các nút điều khiển & tua trên thanh tiến độ -> phát đúng media.control.
            const prevBtn = findActor(layer, 'nusaLockscreenPrevBtn');
            const playPauseBtn = findActor(layer, 'nusaLockscreenPlayPauseBtn');
            const nextBtn = findActor(layer, 'nusaLockscreenNextBtn');
            const track = findActor(layer, 'nusaLockscreenTrack');
            const collapseBtn = findActor(layer, 'nusaLockscreenCollapseBtn');

            if (prevBtn)
                await clickActorCenter(prevBtn);
            if (playPauseBtn)
                await clickActorCenter(playPauseBtn);
            if (nextBtn)
                await clickActorCenter(nextBtn);

            if (track) {
                const [tx, ty] = track.get_transformed_position();
                const [tw, th] = track.get_size();
                await clickAt(tx + tw * 0.25, ty + th / 2);
            }

            await run.sleep(80);
            const actions = sentControls.map(m => m.action);
            const seekMsg = sentControls.find(m => m.action === 'seek');
            run.check('lockscreenControlsDispatchMediaControl',
                actions.includes('prev') && actions.includes('play_pause') && actions.includes('next'));
            run.check('lockscreenSeekDispatchesSeek',
                Boolean(seekMsg) && Math.abs(seekMsg.ms - 50_000) <= 5000);

            // 5. Tạm dừng -> timer dừng ngay (0 timer).
            session._onMessage({...playingMsg, status: 'paused'});
            await run.waitFor(() => !lockscreen.debugState().hasTimer, 'timer stopped on pause', 2000);
            run.check('lockscreenTimerStopsOnPause', !lockscreen.debugState().hasTimer);

            // 6. Tắt lockscreen-controls -> nút không gửi lệnh; tắt lockscreen-enabled -> ẩn layer.
            const countBeforeDisabled = sentControls.length;
            settings.set_boolean('lockscreen-controls', false);
            await run.sleep(50);
            if (playPauseBtn)
                await clickActorCenter(playPauseBtn);
            await run.sleep(60);
            run.check('lockscreenControlsDisabledBlocksInput', sentControls.length === countBeforeDisabled);
            settings.set_boolean('lockscreen-controls', true);

            settings.set_boolean('lockscreen-enabled', false);
            await run.waitFor(() => !lockscreen.debugState().visible, 'lockscreen hidden when disabled', 2000);
            run.check('lockscreenEnabledFalseHides', !lockscreen.debugState().visible && !lockscreen.debugState().hasTimer);
            settings.set_boolean('lockscreen-enabled', true);
            await run.waitFor(() => lockscreen.debugState().visible, 'lockscreen restored when enabled', 2000);

            // 7. Bấm nút thu gọn (▴) -> về lại 290 × 43.
            if (collapseBtn)
                await clickActorCenter(collapseBtn);
            await run.waitFor(() => lockscreen.debugState().mode === 'collapsed', 'lockscreen collapsed via btn', 2000);
            run.check('lockscreenCollapseButtonWorks',
                lockscreen.debugState().mode === 'collapsed' && !lockscreen.debugState().hasTimer);

            // 8. Mở rộng lại rồi mở khoá -> tự reset expanded=false, ẩn layer, xoá timer, hiện lại notch.
            session._onMessage(playingMsg);
            await clickAt(
                expectedCollapsedPos.x + COLLAPSED_SIZE.w / 2,
                expectedCollapsedPos.y + COLLAPSED_SIZE.h / 2,
            );
            await run.waitFor(() => lockscreen.debugState().mode === 'expanded', 'lockscreen re-expanded', 2000);

            Main.sessionMode.popMode('unlock-dialog');
            pushedUnlockMode = false;
            await run.waitFor(() => !Main.sessionMode.isLocked, 'sessionMode unlocked', 3000);
            await run.waitFor(() => !lockscreen.debugState().visible, 'lockscreen hidden on unlock', 3000);

            const afterUnlock = lockscreen.debugState();
            run.check('lockscreenResetsOnUnlock',
                !afterUnlock.visible &&
                afterUnlock.mode === 'hidden' &&
                !afterUnlock.expanded &&
                !afterUnlock.hasTimer);
            await run.waitFor(() => session.notchLayer.actor.visible, 'notch layer restored after unlock', 3000)
                .catch(() => {});
            run.check('lockscreenRestoresNotchOnUnlock', session.notchLayer.actor.visible);

            // 9. Nhận calendar.timer_state (Mốc 6a) -> hiện đồng hồ thu gọn & mở rộng, bấm Tạm dừng/Đặt lại gửi calendar.timer_cmd.
            session._onMessage({t: 'media.state', player: null});
            const runningTimerMsg = {
                t: 'calendar.timer_state',
                phase: 'running',
                mode: 'focus',
                total_ms: 1_500_000,
                remaining_ms: 1_450_000,
                at_ms: Math.floor(GLib.get_monotonic_time() / 1000),
            };
            session._onMessage(runningTimerMsg);
            Main.sessionMode.pushMode('unlock-dialog');
            pushedUnlockMode = true;
            await run.waitFor(() => Main.sessionMode.isLocked, 'sessionMode locked for timer', 3000);
            await run.waitFor(() => lockscreen.debugState().visible, 'lockscreen timer visible', 3000);

            const timerCollapsed = lockscreen.debugState();
            run.check('lockscreenTimerCollapsedShowsAndTicks',
                timerCollapsed.visible &&
                timerCollapsed.mode === 'collapsed' &&
                timerCollapsed.hasTimer &&
                lockscreen.timerDebugState().hasPomodoro);

            await clickAt(
                expectedCollapsedPos.x + COLLAPSED_SIZE.w / 2,
                expectedCollapsedPos.y + COLLAPSED_SIZE.h / 2,
            );
            await run.waitFor(() => lockscreen.debugState().mode === 'expanded', 'lockscreen timer expanded', 2000);

            const timerToggleBtn = findActor(layer, 'nusaLockscreenTimerToggleBtn');
            const timerResetBtn = findActor(layer, 'nusaLockscreenTimerResetBtn');
            if (timerToggleBtn)
                await clickActorCenter(timerToggleBtn);
            if (timerResetBtn)
                await clickActorCenter(timerResetBtn);
            await run.sleep(80);

            const timerActions = sentTimerCmds.map(m => m.action);
            run.check('lockscreenTimerDispatchesCmds',
                timerActions.includes('pause') && timerActions.includes('reset'));

            session._onMessage({...runningTimerMsg, phase: 'idle'});
            await run.waitFor(() => !lockscreen.debugState().visible, 'lockscreen timer hidden on idle', 2000);

            Main.sessionMode.popMode('unlock-dialog');
            pushedUnlockMode = false;
            await run.waitFor(() => !Main.sessionMode.isLocked, 'sessionMode unlocked after timer', 3000);
        } finally {
            client.send = origSend;
            settings.set_boolean('lockscreen-enabled', origEnabled);
            settings.set_boolean('lockscreen-controls', origControls);
            session._onMessage({t: 'media.state', player: null});
            session._onMessage({
                t: 'calendar.timer_state',
                phase: 'idle',
                mode: 'focus',
                total_ms: 1_500_000,
                remaining_ms: 1_500_000,
                at_ms: 0,
            });
            if (pushedUnlockMode) {
                try {
                    Main.sessionMode.popMode('unlock-dialog');
                } catch {
                    // Đã pop trước đó.
                }
            }
            run.moveAway();
            await run.sleep(100);
        }
    },
];
