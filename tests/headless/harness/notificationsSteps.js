// Kịch bản kiểm thử headless tab Thông báo (View::Notifications) và điều hướng tab bằng phím mũi tên.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as MessageTray from 'resource:///org/gnome/shell/ui/messageTray.js';

import * as P from './probes.js';

const MOTION_MS = 400;
const PANEL_W = 625;
const HEADER_CLEAR_DX = Math.round((1380 - PANEL_W) / 2 + 17.5 + 590 - 40);
const HEADER_CLEAR_DY = Math.round(12.5 + 13.75);
const FIRST_ROW_DX = 550;
const FIRST_ROW_DY = 72;

function send(msg) {
    if (!P.session()?.notchClient?.send(msg))
        throw new Error(`could not send ${msg.t}`);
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

async function pressKey(run, keyboard, keyval) {
    keyboard.notify_keyval(GLib.get_monotonic_time(), keyval, Clutter.KeyState.PRESSED);
    await run.sleep(30);
    keyboard.notify_keyval(GLib.get_monotonic_time(), keyval, Clutter.KeyState.RELEASED);
    await run.sleep(150);
}

export const steps = [
    async function runNotificationsAndArrowKeySteps(run) {
        const session = run.session();
        const notifFeat = session?.feature?.('notifications') ?? null;
        run.check('notificationsFeatureRegistered', notifFeat !== null);
        if (!session || !notifFeat)
            return;

        const hasDemo = GLib.getenv('NUSA_DEMO') === '1';
        const desktopSettings = new Gio.Settings({schema_id: 'org.gnome.desktop.notifications'});
        const origShowBanners = desktopSettings.get_boolean('show-banners');
        const seat = Clutter.get_default_backend().get_default_seat();
        const keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        await run.sleep(300);

        let source1 = null;
        let source2 = null;
        try {
            desktopSettings.set_boolean('show-banners', true);
            run.moveAway();
            await waitConcealed(run);
            await run.sleep(200);

            // 1. Tạo thông báo thật trong GNOME Shell -> bật banner ngắn trên notch thu gọn.
            const baseIncoming = notifFeat.stats().incomingCount;
            source1 = new MessageTray.Source({
                title: 'Nusa Test App',
                icon: new Gio.ThemedIcon({name: 'dialog-information-symbolic'}),
            });
            Main.messageTray.add(source1);

            const n1 = new MessageTray.Notification({
                source: source1,
                title: 'Thông báo thử 1',
                body: 'Nội dung chi tiết thông báo 1',
            });
            let n1Activated = 0;
            n1.connect('activated', () => {
                n1Activated += 1;
            });
            source1.addNotification(n1);

            await run.waitFor(
                () => notifFeat.stats().incomingCount >= baseIncoming + 1 &&
                    session.debugState.reveal.revealed === true &&
                    session.debugState.reveal.activity === true,
                'notification banner reveals collapsed notch',
                3000,
            );
            const popPick = await run.waitPick(P.PILL, true, 1500);
            run.check(
                'notificationsIncomingPopCollapsed',
                popPick.ok && session.debugState.reveal.reason === 'activity' && !Main.messageTray.visible,
            );

            // 2. Click lên banner thu gọn -> mở thẳng vào View::Notifications.
            await run.pointer.click(P.screenPoint(P.PILL));
            await run.waitFor(
                () => session.debugState.state.expanded === true &&
                    session.debugState.state.view === 'notifications',
                'clicking notification banner opens notifications view',
                3000,
            );
            // Đưa chuột ngay vào vùng an toàn trong mọi màn để giữ hover trước khi hết hạn thu gọn.
            run.pointer.moveTo(...P.screenPoint({dx: 690, dy: 80}));
            await run.waitFor(
                () => session.debugState.reveal.hovered === true,
                'hover inside notifications panel',
                1500,
            );
            await run.sleep(MOTION_MS + 100);
            run.check(
                'notificationsClickBannerOpensTab',
                session.debugState.state.expanded === true &&
                session.debugState.state.view === 'notifications',
            );

            const probeNotif = await run.probe('07-notifications');
            run.check('notificationsViewRendered', probeNotif?.session?.state?.view === 'notifications');

            // 3. Kiểm tra mũi tên Right xoay vòng qua cuối (-> demo ->) home, và Left nhảy cóc qua tab mờ.
            await pressKey(run, keyboard, Clutter.KEY_Right);
            if (hasDemo) {
                await run.waitFor(() => session.debugState.state.view === 'demo', 'step right to demo', 1500);
                await pressKey(run, keyboard, Clutter.KEY_Right);
            }
            await run.waitFor(() => session.debugState.state.view === 'home', 'step right wraps to home', 1500);
            const wrappedRightToHome = session.debugState.state.view === 'home';
            run.check('notificationsKeyRightWrapsHome', wrappedRightToHome);

            await pressKey(run, keyboard, Clutter.KEY_Left);
            if (hasDemo) {
                await run.waitFor(() => session.debugState.state.view === 'demo', 'step left back to demo', 1500);
                await pressKey(run, keyboard, Clutter.KEY_Left);
            }
            await run.waitFor(
                () => session.debugState.state.view === 'notifications',
                'step left to notifications',
                1500,
            );
            await pressKey(run, keyboard, Clutter.KEY_Left);
            await run.waitFor(() => session.debugState.state.view === 'files', 'step left to files', 1500);
            const steppedLeftToFiles = session.debugState.state.view === 'files';

            await pressKey(run, keyboard, Clutter.KEY_Left);
            await run.waitFor(
                () => session.debugState.state.view === 'tray',
                'step left skips dimmed Ai & Prompter to tray',
                1500,
            );
            const skippedDimmedToTray = session.debugState.state.view === 'tray';
            run.check('notificationsKeyLeftSkipsDimmed', steppedLeftToFiles && skippedDimmedToTray);

            // Quay lại View::Notifications bằng mũi tên Right.
            await pressKey(run, keyboard, Clutter.KEY_Right);
            await run.waitFor(() => session.debugState.state.view === 'files', 'step right to files', 1500);
            await pressKey(run, keyboard, Clutter.KEY_Right);
            await run.waitFor(
                () => session.debugState.state.view === 'notifications',
                'step right back to notifications',
                1500,
            );
            await run.sleep(MOTION_MS + 100);

            // 4. Bấm hàng thông báo đầu -> gọi notification.activate() và thu gọn notch.
            await run.pointer.click(P.screenPoint({dx: FIRST_ROW_DX, dy: FIRST_ROW_DY}));
            await run.waitFor(
                () => n1Activated === 1 && session.debugState.state.expanded === false,
                'clicking row activates notification and collapses notch',
                3000,
            );
            run.check(
                'notificationsRowClickActivatesAndCollapses',
                n1Activated === 1 && session.debugState.state.expanded === false,
            );

            // 5. Thêm thông báo mới -> mở tab Thông báo -> bấm "Xoá hết" -> sạch thông báo trong MessageTray.
            source2 = new MessageTray.Source({
                title: 'Nusa Clear Test',
                icon: new Gio.ThemedIcon({name: 'dialog-information-symbolic'}),
            });
            Main.messageTray.add(source2);
            const n2 = new MessageTray.Notification({
                source: source2,
                title: 'Thông báo cần xoá',
                body: 'Sẽ bị xoá bằng nút Xoá hết',
            });
            source2.addNotification(n2);

            await run.waitFor(
                () => source2.notifications.length === 1 && session.debugState.reveal.activity === true,
                'second notification active',
                3000,
            );
            await run.waitPick(P.PILL, true, 1500);
            await run.pointer.click(P.screenPoint(P.PILL));
            await run.waitFor(
                () => session.debugState.state.expanded === true &&
                    session.debugState.state.view === 'notifications',
                'reopen notifications view for clear check',
                3000,
            );
            run.pointer.moveTo(...P.screenPoint({dx: 690, dy: 80}));
            await run.waitFor(
                () => session.debugState.reveal.hovered === true,
                'hover inside notifications panel before clear',
                1500,
            );
            await run.sleep(MOTION_MS + 100);

            await run.pointer.click(P.screenPoint({dx: HEADER_CLEAR_DX, dy: HEADER_CLEAR_DY}));
            await run.waitFor(
                () => source2.notifications.length === 0 && notifFeat.stats().activeCount === 0,
                'clear button destroys non-resident notifications',
                3000,
            );
            run.check(
                'notificationsClearDestroysAll',
                source2.notifications.length === 0 && notifFeat.stats().activeCount === 0,
            );

            // Trả last_view về 'home' rồi ẩn sạch trước glassSteps.
            run.pointer.moveTo(...P.screenPoint({dx: 690, dy: 80}));
            await run.waitFor(
                () => session.debugState.reveal.hovered === true,
                'hover inside notifications panel before key right',
                1500,
            );
            await pressKey(run, keyboard, Clutter.KEY_Right);
            if (hasDemo) {
                await run.waitFor(() => session.debugState.state.view === 'demo', 'return right via demo', 1500);
                await pressKey(run, keyboard, Clutter.KEY_Right);
            }
            await run.waitFor(() => session.debugState.state.view === 'home', 'reset view to home', 1500);
            await run.sleep(MOTION_MS + 100);

            send({t: 'close', reason: 'key'});
            run.moveAway();
            await run.sleep(MOTION_MS + 100);
            send({t: 'reveal', on: false, reason: 'key'});
            await waitConcealed(run);
            await run.waitFor(() => !session.debugState.reveal.activity, 'notifications activity cleared', 3000);
        } finally {
            desktopSettings.set_boolean('show-banners', origShowBanners);
            for (const src of [source1, source2]) {
                if (src && Main.messageTray.contains(src)) {
                    try {
                        src.destroy(MessageTray.NotificationDestroyedReason.SOURCE_CLOSED);
                    } catch {
                        // Đã huỷ.
                    }
                }
            }
            run.moveAway();
            await waitConcealed(run).catch(() => {});
        }
    },
];
