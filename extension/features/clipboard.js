// Chỗ dành sẵn cho Mốc 4 (Clipboard). Chỉ nhánh `m4-clipboard` sửa file này (`tools/feature-scope.txt`).
// Luật Ghi chú T8: dừng đọc clipboard khi `Main.sessionMode.isLocked`.

export const PREFIX = 'clipboard';

/** @returns {{onMessage(msg: object): void, onClientReady(): void, destroy(): void}} */
export function create({_send, _log, _settings} = {}) {
    return {
        onMessage(_msg) {},
        onClientReady() {},
        destroy() {},
    };
}
