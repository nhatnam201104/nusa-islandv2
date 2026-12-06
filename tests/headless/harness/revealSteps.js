// Kịch bản ẩn/hiện theo quyết định 10, hai biến thể:
// - edgeSteps: không có hidetopbar, extension tự dựng rào áp lực ở giữa mép trên.
// - autohideSteps: có hidetopbar, rào của nó gọi thanh xuống và notch ghép vào thanh. Kèm thí nghiệm S14.

import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import * as Layout from 'resource:///org/gnome/shell/ui/layout.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {PlainClient} from './plainClient.js';
import * as P from './probes.js';

const HIDE_DELAY_MS = 1000; // khoá hide-delay mặc định
const COOLDOWN_MS = 500; // khoá reveal-cooldown mặc định
const COLLAPSE_AFTER_LEAVE_MS = 400; // app.rs
const TIMER_SLACK_MS = 600;

function getSettings() {
    return Main.extensionManager.lookup(P.PRODUCT)?.stateObj?.getSettings?.() ?? null;
}

/** @param {object} run Run trong extension.js */
export async function edgeSteps(run) {
    const settings = getSettings();
    const origHoverExpand = settings?.get_boolean('hover-expand') ?? true;

    try {
        // Giữ hover-expand=false lúc probe 01-edge-revealed (ngủ 700 ms) và hoverKeepsRevealed (1600 ms)
        // để bước 2 (500 ms) không tự mở rộng trong lúc kiểm tra trạng thái thu gọn.
        settings?.set_boolean('hover-expand', false);

        const reveal = await run.revealByPointer();
        let probe = await run.probe('01-edge-revealed');
        run.timing('edgeReveal', reveal);
        run.check('edgePushReveals', reveal.ok && probe.session.reveal.reason === 'edge' &&
            !probe.session.reveal.expanded);
        run.check('dockedInVisiblePanel', probe.session.dock !== null);
        run.check('aroundNotchIsClickThrough', probe.pick.body !== 'notch' && probe.pick.outside !== 'notch');

        // Con trỏ đang ở trên viên nang: giữ hiện thu gọn, không tự mở rộng khi hover-expand=false.
        run.pointer.moveTo(...P.screenPoint(P.PILL));
        await run.sleep(HIDE_DELAY_MS + TIMER_SLACK_MS);
        run.check('hoverKeepsRevealed', P.pickAt(P.PILL) === 'notch' &&
            !P.session().debugState.reveal.expanded);

        run.moveAway();
        const hide = await run.waitPick(P.PILL, false, HIDE_DELAY_MS * 3);
        run.timing('hideAfterLeave', hide);
        run.check('hidesAboutOneSecondAfterLeave', hide.ok && hide.ms >= HIDE_DELAY_MS - 100 &&
            hide.ms <= HIDE_DELAY_MS + TIMER_SLACK_MS);

        // Đẩy lại ngay trong cooldown: không hiện.
        await run.pointer.pushTopEdge(run.centerX(), P.monitor().y);
        run.check('cooldownBlocksImmediateReveal', !(await run.waitPick(P.PILL, true, 200)).ok);
        run.moveAway();
        await run.sleep(COOLDOWN_MS + 200);
        run.check('revealsAfterCooldown', (await run.revealByPointer()).ok);
        run.moveAway();
        await run.waitPick(P.PILL, false, HIDE_DELAY_MS * 3);

        // Giữ nút chuột (như kéo cửa sổ lên mép): không hiện.
        await run.sleep(COOLDOWN_MS + 200);
        run.pointer.moveTo(run.centerX(), P.monitor().y + 1);
        run.pointer.button(true);
        await run.pointer.pushTopEdge(run.centerX(), P.monitor().y);
        const whileDragging = await run.waitPick(P.PILL, true, 300);
        run.pointer.button(false);
        run.check('pushWithButtonHeldIgnored', !whileDragging.ok);
        run.moveAway();
        await run.sleep(COOLDOWN_MS + 200);

        // Quy tắc 2 bước chống di chuột nhầm (hover-expand = true, 250 ms + 500 ms).
        settings?.set_boolean('hover-expand', true);

        // 1. Lướt nhanh qua vùng giữa mép trên (< 250 ms) → không kích hoạt Bước 1.
        run.pointer.moveTo(...P.screenPoint(P.PILL));
        await run.sleep(100);
        run.moveAway();
        await run.sleep(300);
        run.check('topHoverBriefPassIgnored',
            !P.session().debugState.reveal.revealed && P.pickAt(P.PILL) !== 'notch');

        // 2. Giữ nút chuột khi di vào vùng giữa mép trên → không kích hoạt Bước 1.
        run.pointer.moveTo(run.centerX(), P.monitor().y + 100);
        run.pointer.button(true);
        run.pointer.moveTo(...P.screenPoint(P.PILL));
        await run.sleep(400);
        const topHoverHeldRevealed = P.session().debugState.reveal.revealed || P.pickAt(P.PILL) === 'notch';
        run.pointer.button(false);
        run.moveAway();
        await run.sleep(150);
        run.check('topHoverWithButtonHeldIgnored', !topHoverHeldRevealed);

        // 3. Giữ chuột liên tục ở giữa mép trên (>= 250 ms) → Bước 1 hiện thu gọn (reason === 'hover', !expanded).
        run.pointer.moveTo(...P.screenPoint(P.PILL));
        const step1 = await run.waitPick(P.PILL, true, 900);
        run.timing('hoverStep1Reveal', step1);
        run.check('hoverStep1RevealsCollapsed',
            step1.ok &&
            step1.ms >= 180 &&
            P.session().debugState.reveal.reason === 'hover' &&
            !P.session().debugState.reveal.expanded);

        // 4. Tiếp tục giữ trên viên nang thu gọn (>= 500 ms) → Bước 2 mở rộng ra Home.
        const step2StartUs = GLib.get_monotonic_time();
        await run.waitFor(
            () => P.session()?.debugState?.reveal?.expanded === true &&
                P.session()?.debugState?.state?.view === 'home',
            'step 2 hover expand to home',
            1800,
        );
        const step2Body = await run.waitPick(P.BODY, true, 1000);
        const step2Ms = P.msSince(step2StartUs);
        run.timing('hoverStep2Expand', {ok: step2Body.ok, ms: step2Ms});
        run.check('hoverStep2ExpandsHome',
            step2Body.ok &&
            step2Ms >= 400 &&
            P.session().debugState.reveal.expanded === true &&
            P.session().debugState.state.view === 'home');

        // 5. Rời khỏi panel mở rộng → thu gọn (400 ms) không nảy lại (expandBlocked), rồi ẩn (1000 ms).
        run.moveAway();
        const leaveUs = GLib.get_monotonic_time();
        await run.waitFor(() => !P.session()?.debugState?.reveal?.expanded, 'step 2 collapse after leave', 1500);
        const collapsedStayed = !P.session().debugState.reveal.expanded &&
            !P.session().debugState.reveal.expandBlocked;
        const step2Hide = await run.waitPick(P.PILL, false, HIDE_DELAY_MS * 3);
        const step2LeaveHideMs = P.msSince(leaveUs);
        run.timing('hoverLeaveCollapseHideMs', step2LeaveHideMs);
        run.check('hoverExpandedLeaveCollapsesThenHides',
            collapsedStayed &&
            step2Hide.ok &&
            !P.session().debugState.reveal.revealed &&
            step2LeaveHideMs >= COLLAPSE_AFTER_LEAVE_MS + HIDE_DELAY_MS - 150);

        // 6. Tắt hover-expand → giữ trên viên nang thu gọn sau Bước 1 không tự mở rộng.
        await run.sleep(COOLDOWN_MS + 200);
        settings?.set_boolean('hover-expand', false);
        run.pointer.moveTo(...P.screenPoint(P.PILL));
        const hoverOnly = await run.waitPick(P.PILL, true, 900);
        await run.sleep(850);
        const stayedCollapsedOnly = hoverOnly.ok &&
            P.session().debugState.reveal.revealed &&
            P.session().debugState.reveal.reason === 'hover' &&
            !P.session().debugState.reveal.expanded &&
            P.pickAt(P.PILL) === 'notch' &&
            P.pickAt(P.BODY) !== 'notch';
        run.check('hoverExpandDisabledStaysCollapsed', stayedCollapsedOnly);
        run.moveAway();
        await run.waitPick(P.PILL, false, HIDE_DELAY_MS * 3);

        settings?.set_boolean('hover-expand', true);
        await run.sleep(COOLDOWN_MS + 200);

        run.check('dockIgnoresUiGroupStartupScale', checkDockIgnoresUiGroupScale());

        await expandAndRelease(run, '02');
    } finally {
        settings?.set_boolean('hover-expand', origHoverExpand);
    }
}

/** @param {object} run @param {object|null} [hidetopbarSettings] */
export async function autohideSteps(run, hidetopbarSettings = null) {
    const {panelBox} = Main.layoutManager;
    const settings = getSettings();
    const origHoverExpand = settings?.get_boolean('hover-expand') ?? true;

    try {
        if (hidetopbarSettings?.get_boolean('enable-intellihide')) {
            await run.waitFor(() => P.session().debugState.dock !== null &&
                P.session().debugState.reveal.revealed, 'unified bar shown when desktop clear', 5000);
            const clearShown = P.session().debugState.dock !== null &&
                P.session().debugState.reveal.revealed;

            let overlapHidden = false;
            const plain = new PlainClient(GLib.build_filenamev([run.harnessDir, 'plainWindow.py']));
            try {
                await run.waitFor(() => plain.isShown(), 'plain window for intellihide test');
                const m = P.monitor();
                plain.window.move_resize_frame(true, m.x, m.y, m.width, 300);
                await run.waitFor(() => P.session().debugState.dock === null &&
                    !P.session().debugState.reveal.revealed, 'hidetopbar hides unified bar on overlap', 5000);
                overlapHidden = P.session().debugState.dock === null &&
                    !P.session().debugState.reveal.revealed;
            } finally {
                plain.destroy();
            }

            await run.waitFor(() => P.session().debugState.dock !== null &&
                P.session().debugState.reveal.revealed, 'unified bar returns when window closes', 5000);
            const restoredShown = P.session().debugState.dock !== null &&
                P.session().debugState.reveal.revealed;
            run.check('intellihideShowsWhenClearAndHidesOnOverlap',
                clearShown && overlapHidden && restoredShown);

            hidetopbarSettings.set_boolean('enable-intellihide', false);
        }

        await run.waitFor(() => P.session().debugState.dock === null &&
            !P.session().debugState.reveal.revealed, 'hidetopbar to hide the panel', 5000);
        run.check('noOwnBarrierWithHidetopbar', !P.session().debugState.hasEdgeBarrier);
        run.check('autohideHiddenIgnoresUiGroupScale', withUiGroupStartupScale(() => {
            P.session()._dock.sync();
            return P.session().debugState.dock === null && !P.session().debugState.reveal.revealed;
        }));

        // S14: hai rào chồng nhau ở mép trên có cùng nhận hit không?
        settings?.set_boolean('hover-expand', false);
        const s14 = createTestBarrier();
        const reveal = await run.revealByPointer();
        let probe = await run.probe('01-panel-revealed');
        s14.destroy();
        run.timing('s14', {testBarrierTriggered: s14.triggered, panelShown: probe.session.dock !== null});
        run.timing('panelReveal', reveal);
        run.check('panelSlideRevealsDockedNotch', reveal.ok && probe.session.dock !== null &&
            probe.session.reveal.reason === 'panel');

        run.moveAway();
        const conceal = await run.waitPick(P.PILL, false, 4000);
        probe = await run.probe('02-panel-retreated');
        run.timing('panelRetreatConceal', conceal);
        run.check('panelRetreatConceals', conceal.ok && !probe.session.reveal.revealed);
        run.timing('panelYAfterRetreat', panelBox.y);

        settings?.set_boolean('hover-expand', true);
        await run.sleep(COOLDOWN_MS + 200);
        await expandAndRelease(run, '03');

        // Hover nhẹ vào dải giữa mép trên khi thanh đang ẩn -> hiện cả thanh + notch, giữ chuột -> mở rộng,
        // đưa chuột xuống thân panel -> vẫn giữ top bar không tụt mất, rời chuột -> cả hai cùng ẩn.
        await run.waitFor(() => P.session().debugState.dock === null &&
            !P.session().debugState.reveal.revealed, 'conceal before gentle hover', 4000);
        await run.sleep(COOLDOWN_MS + 200);
        run.pointer.moveTo(run.centerX(), P.monitor().y);
        await run.waitFor(
            () => P.session()?.debugState?.reveal?.revealed === true &&
                P.session()?.debugState?.dock !== null &&
                panelBox.visible &&
                panelBox.y === P.monitor().y,
            'gentle top-center hover reveals unified bar',
            2000,
        );
        const step1UnifiedOk = P.session().debugState.reveal.revealed === true &&
            P.session().debugState.dock !== null &&
            panelBox.visible;
        run.pointer.moveTo(...P.screenPoint(P.PILL));
        await run.waitFor(
            () => P.session()?.debugState?.reveal?.expanded === true &&
                P.session()?.debugState?.state?.view === 'home',
            'step 2 hover expands home from gentle reveal',
            2000,
        );
        run.pointer.moveTo(...P.screenPoint(P.BODY));
        await run.sleep(500);
        const panelHeldOnExpandedBody = panelBox.visible && panelBox.y === P.monitor().y;
        run.moveAway();
        const gentleGone = await run.waitPick(P.PILL, false, COLLAPSE_AFTER_LEAVE_MS + HIDE_DELAY_MS + 2000);
        await run.waitFor(
            () => P.session().debugState.dock === null && !P.session().debugState.reveal.revealed && !panelBox.visible,
            'unified bar conceals together after leave',
            3000,
        );
        run.check('autohideGentleHoverSyncsPanelAndExpands',
            step1UnifiedOk && panelHeldOnExpandedBody && gentleGone.ok && !panelBox.visible);
    } finally {
        settings?.set_boolean('hover-expand', origHoverExpand);
    }
}

// Mở rộng bằng click, đưa chuột xuống thân panel (ra khỏi thanh), rồi rời hẳn: thu gọn rồi ẩn.
async function expandAndRelease(run, prefix) {
    run.check(`${prefix}RevealBeforeExpand`, (await run.revealByPointer()).ok);
    const dockedOffset = [P.layerActor().translation_x, P.layerActor().translation_y];
    await run.pointer.click(P.screenPoint(P.PILL));
    const expand = await run.waitPick(P.BODY, true);
    run.pointer.moveTo(...P.screenPoint(P.BODY));
    let probe = await run.probe(`${prefix}-expanded`, {extraWaitMs: HIDE_DELAY_MS});
    run.timing('expandByClick', {...expand, dockedOffset});
    run.check('clickExpands', expand.ok);
    run.check('expandedPanelSticksToTopEdge', probe.layerTranslation?.[0] === 0 && probe.layerTranslation?.[1] === 0);
    run.check('expandedStaysWhilePointerOnIt', probe.pick.body === 'notch' && probe.session.reveal.revealed);
    run.check('outsideStaysClickThrough', probe.pick.outside !== 'notch');

    run.moveAway();
    const gone = await run.waitPick(P.PILL, false, COLLAPSE_AFTER_LEAVE_MS + HIDE_DELAY_MS + 2000);
    probe = await run.probe(`${prefix}-hidden-after-leave`);
    run.timing('collapseThenHide', gone);
    // Thu gọn xong thì translation về đúng chỗ ghép hiện tại (thanh hidetopbar có thể đã thu lên).
    const expectedY = probe.session.dock === null ? 0 : dockedOffset[1];
    run.check('collapsesThenHidesAfterLeave', gone.ok && !probe.session.reveal.revealed &&
        probe.layerTranslation?.[1] === expectedY);
}

// Rào thứ hai đặt đúng chỗ rào riêng của Proj sẽ nằm, để xem nó có nhận hit khi hidetopbar cũng có rào.
function createTestBarrier() {
    const m = P.monitor();
    const pressure = new Layout.PressureBarrier(100, 1000, Shell.ActionMode.NORMAL);
    const x1 = m.x + Math.round((m.width - 290) / 2);
    const barrier = new Meta.Barrier({
        backend: global.backend, x1, x2: x1 + 290, y1: m.y, y2: m.y,
        directions: Meta.BarrierDirection.POSITIVE_Y,
    });
    pressure.addBarrier(barrier);
    const result = {
        triggered: false,
        destroy() {
            pressure.disconnect(id);
            pressure.removeBarrier(barrier);
            barrier.destroy();
            pressure.destroy();
        },
    };
    const id = pressure.connect('trigger', () => {
        result.triggered = true;
    });
    return result;
}

function withUiGroupStartupScale(fn) {
    const uiGroup = Main.layoutManager.uiGroup;
    const [origPx, origPy] = uiGroup.get_pivot_point();
    const [origSx, origSy] = uiGroup.get_scale();
    try {
        uiGroup.set_pivot_point(0.5, 0.5);
        uiGroup.set_scale(0.75, 0.75);
        return fn();
    } finally {
        uiGroup.set_scale(origSx, origSy);
        uiGroup.set_pivot_point(origPx, origPy);
        P.session()?._dock?.sync();
    }
}

function checkDockIgnoresUiGroupScale() {
    const session = P.session();
    const layer = P.layerActor();
    if (!session || !layer)
        return false;
    session._dock.sync();
    const normalTx = layer.translation_x;
    const normalTy = layer.translation_y;
    const scaled = withUiGroupStartupScale(() => {
        session._dock.sync();
        return {tx: layer.translation_x, ty: layer.translation_y};
    });
    return scaled.tx === normalTx && scaled.ty === normalTy && Math.abs(scaled.ty) <= 6;
}
