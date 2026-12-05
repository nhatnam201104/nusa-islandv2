// Chỗ dành sẵn cho Mốc 3 (Hệ thống / OSD). Chỉ nhánh `m3-system` sửa file này (`tools/feature-scope.txt`).

export const PREFIX = 'system';

/** @returns {{onMessage(msg: object): void, onClientReady(): void, destroy(): void}} */
export function create({_send, _log, _settings} = {}) {
    return {
        onMessage(_msg) {},
        onClientReady() {},
        destroy() {},
    };
}
