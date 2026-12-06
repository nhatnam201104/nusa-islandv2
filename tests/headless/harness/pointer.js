// Con trỏ ảo: di chuyển, click, đẩy vào mép trên như người dùng thật (bẫy 10 của spike).

import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';

const DEVICE_READY_MS = 300;
const CLICK_GAP_MS = 30;
const PUSH_COUNT = 20;
const PUSH_STEP_PX = 15;
const PUSH_GAP_MS = 16;

export class VirtualPointer {
    static async create(sleep) {
        const seat = Clutter.get_default_backend().get_default_seat();
        const device = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        // Thiết bị ảo được thêm bất đồng bộ: sự kiện gửi ngay sau khi tạo bị rơi (bẫy 9).
        await sleep(DEVICE_READY_MS);
        return new VirtualPointer(device, sleep);
    }

    constructor(device, sleep) {
        this._device = device;
        this._sleep = sleep;
    }

    moveTo(x, y) {
        this._device.notify_absolute_motion(GLib.get_monotonic_time(), x, y);
    }

    button(isPressed) {
        this._device.notify_button(GLib.get_monotonic_time(), Clutter.BUTTON_PRIMARY,
            isPressed ? Clutter.ButtonState.PRESSED : Clutter.ButtonState.RELEASED);
    }

    async click([x, y]) {
        this.moveTo(x, y);
        await this._sleep(CLICK_GAP_MS);
        this.button(true);
        await this._sleep(CLICK_GAP_MS);
        this.button(false);
    }

    /** Chạm nhẹ mép trên (2 px, dưới ngưỡng áp lực 100 px) để kích hoạt rào chạm nhẹ ngưỡng 0. */
    async touchTopEdge(x, topY) {
        this.moveTo(x, topY + 1);
        await this._sleep(16);
        this._device.notify_relative_motion(GLib.get_monotonic_time(), 0, -2);
    }

    /** Đưa chuột lên mép trên tại `x` rồi đẩy lên liên tục ~320 ms. */
    async pushTopEdge(x, topY) {
        this.moveTo(x, topY + 1);
        for (let i = 0; i < PUSH_COUNT; i++) {
            this._device.notify_relative_motion(GLib.get_monotonic_time(), 0, -PUSH_STEP_PX);
            await this._sleep(PUSH_GAP_MS);
        }
    }
}
