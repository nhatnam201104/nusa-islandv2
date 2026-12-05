// Kịch bản ẩn/hiện theo quyết định 10, hai biến thể:
// - edgeSteps: không có hidetopbar, extension tự dựng rào áp lực ở giữa mép trên.
// - autohideSteps: có hidetopbar, rào của nó gọi thanh xuống và notch ghép vào thanh. Kèm thí nghiệm S14.

import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import * as Layout from 'resource:///org/gnome/shell/ui/layout.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import * as P from './probes.js';

const HIDE_DELAY_MS = 1000; // khoá hide-delay mặc định
const COOLDOWN_MS = 500; // khoá reveal-cooldown mặc định
const COLLAPSE_AFTER_LEAVE_MS = 400; // app.rs
const TIMER_SLACK_MS = 600;

/** @param {object} run Run trong extension.js */
export async function edgeSteps(run) {
    const reveal = await run.revealByPointer();
    let probe = await run.probe('01-edge-revealed');
    run.timing('edgeReveal', reveal);
    run.check('edgePushReveals', reveal.ok && probe.session.reveal.reason === 'edge');
    run.check('dockedInVisiblePanel', probe.session.dock !== null);
    run.check('aroundNotchIsClickThrough', probe.pick.body !== 'notch' && probe.pick.outside !== 'notch');

    // Con trỏ đang ở trên viên nang: không ẩn.
    run.pointer.moveTo(...P.screenPoint(P.PILL));
    await run.sleep(HIDE_DELAY_MS + TIMER_SLACK_MS);
    run.check('hoverKeepsRevealed', P.pickAt(P.PILL) === 'notch');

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

    await expandAndRelease(run, '02');
}

/** @param {object} run */
export async function autohideSteps(run) {
    const {panelBox} = Main.layoutManager;
    await run.waitFor(() => P.session().debugState.dock === null, 'hidetopbar to hide the panel', 5000)
        .catch(() => {});
    run.check('noOwnBarrierWithHidetopbar', !P.session().debugState.hasEdgeBarrier);

    // S14: hai rào chồng nhau ở mép trên có cùng nhận hit không?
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

    await run.sleep(COOLDOWN_MS + 200);
    await expandAndRelease(run, '03');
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
    const x1 = m.x + Math.round((m.width - 232) / 2);
    const barrier = new Meta.Barrier({
        backend: global.backend, x1, x2: x1 + 232, y1: m.y, y2: m.y,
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
