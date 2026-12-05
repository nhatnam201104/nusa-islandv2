// Feature `media` phía extension (Mốc 2, T11): thuần ESM, không import `gi://`.
// Nhận tin `media.state` từ tiến trình Rust và giữ bản mới nhất cho Mốc 5 (màn hình khoá)
// cũng như kịch bản headless đọc qua `latest()`.
// Quy tắc riêng tư (Ghi chú T1): không bao giờ ghi `title` hay `artist` ra log ở mức trên `debug`.

export const PREFIX = 'media';

/**
 * Tạo instance của feature `media` cho `featureRouter`.
 *
 * @param {object} [ctx]
 * @param {(msg: object) => void} [ctx.send] Hàm gửi tin tới tiến trình Rust.
 * @param {{debug?: Function, info?: Function, warn?: Function, error?: Function}} [ctx.log] Bộ ghi log có tiền tố.
 * @param {object|null} [ctx.settings] GSettings của extension (chưa dùng ở Mốc 2).
 * @returns {{
 *   onMessage(msg: object): void,
 *   latest(): object|null,
 *   onClientReady(): void,
 *   destroy(): void,
 * }}
 */
export function create({send: _send, log, settings: _settings} = {}) {
    let latestState = null;

    return {
        /**
         * Xử lý tin `media.*` từ tiến trình Rust.
         * Chỉ cập nhật trạng thái khi nhận `media.state`; không ghi tên bài/nghệ sĩ ở mức `info` trở lên.
         *
         * @param {object} msg Tin JSON đã parse từ stdout của tiến trình Rust.
         */
        onMessage(msg) {
            if (!msg || typeof msg !== 'object' || msg.t !== 'media.state')
                return;
            latestState = cloneState(msg);
            // Chỉ ghi thông tin không định danh bài hát ở mức debug.
            log?.debug?.(`state player=${latestState.player ?? 'null'} status=${latestState.status ?? 'none'}`);
        },

        /**
         * Trả bản chụp `media.state` mới nhất, hoặc `null` nếu chưa nhận / đã reset.
         *
         * @returns {object|null}
         */
        latest() {
            return latestState;
        },

        /**
         * Tiến trình Rust vừa khởi động lại: xoá trạng thái cũ, chờ bản `media.state` mới từ Rust.
         */
        onClientReady() {
            latestState = null;
        },

        /**
         * Dọn dẹp khi tắt extension hoặc huỷ phiên.
         */
        destroy() {
            latestState = null;
        },
    };
}

/**
 * Sao chép nông object `media.state` (kèm `can` nếu có) để bên ngoài không sửa nhầm trạng thái nội bộ.
 *
 * @param {object} msg
 * @returns {object}
 */
function cloneState(msg) {
    if (msg.can && typeof msg.can === 'object')
        return {...msg, can: {...msg.can}};
    return {...msg};
}
