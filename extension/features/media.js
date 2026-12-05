// Chỗ dành sẵn cho Mốc 2 (Media / MPRIS). Chỉ nhánh `m2-media` sửa file này (`tools/feature-scope.txt`).

export const PREFIX = 'media';

/** @returns {{onMessage(msg: object): void, onClientReady(): void, destroy(): void}} */
export function create({_send, _log, _settings} = {}) {
    return {
        onMessage(_msg) {},
        onClientReady() {},
        destroy() {},
    };
}
