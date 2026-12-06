// Feature Khay tệp kéo-thả phía extension (Mốc 6b — stub Pha 0).
// Thuần JS ở top-level (không static import `gi://` hay `resource:///`) để chạy thẳng với `node --test`.

export const PREFIX = 'tray';

export function create() {
    return {
        onMessage() {},
        onClientReady() {},
        destroy() {},
    };
}
