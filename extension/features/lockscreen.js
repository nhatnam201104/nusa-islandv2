// Chỗ dành sẵn cho Mốc 5 (Lock screen). Chỉ nhánh `m5-lockscreen` sửa file này (`tools/feature-scope.txt`).
// Không có tin riêng từ Rust: nhận chuyển tiếp tin `media.*` từ session.

export const PREFIX = 'lockscreen';
export const WATCHES = ['media'];

/** @returns {{onMessage(msg: object): void, onClientReady(): void, destroy(): void}} */
export function create({_send, _log, _settings} = {}) {
    return {
        onMessage(_msg) {},
        onClientReady() {},
        destroy() {},
    };
}
