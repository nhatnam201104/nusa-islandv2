// Bộ định tuyến tin `<feature>.*` và quản lý vòng đời các feature phía extension (nền chung T8).
// Thuần JS, không import gi://, để test trực tiếp bằng `node --test tests/unit`.

/**
 * @param {Array<{PREFIX: string, WATCHES?: string[], create: Function}>} descriptors
 * @param {{send: (msg: object) => void, log: object, settings: object|null}} ctx
 */
export function createFeatureRouter(descriptors, {send, log, settings}) {
    const knownPrefixes = new Set();
    const entries = [];

    for (const descriptor of descriptors) {
        const prefix = descriptor?.PREFIX;
        if (typeof prefix !== 'string' || prefix.length === 0) {
            log.error('feature descriptor missing PREFIX, skipped');
            continue;
        }
        if (knownPrefixes.has(prefix)) {
            log.error(`feature '${prefix}' registered twice, keeping the first`);
            continue;
        }
        knownPrefixes.add(prefix);
        const featureLog = prefixedLog(log, prefix);
        try {
            const instance = descriptor.create({send, log: featureLog, settings});
            entries.push({
                prefix,
                watches: Array.isArray(descriptor.WATCHES) ? descriptor.WATCHES : [],
                instance,
            });
        } catch (e) {
            log.error(`feature '${prefix}' failed in create: ${e?.message ?? e}`);
        }
    }

    return {
        /**
         * Định tuyến tin từ tiến trình Rust. Trả `true` nếu là tin có tiền tố (đã xử lý hoặc đã
         * cảnh báo), `false` nếu là tin của `core` (không có dấu chấm).
         */
        route(msg) {
            if (typeof msg?.t !== 'string' || !msg.t.includes('.'))
                return false;
            const dot = msg.t.indexOf('.');
            const prefix = msg.t.slice(0, dot);
            const name = msg.t.slice(dot + 1);
            if (!prefix || !name) {
                log.warn(`malformed feature message '${msg.t}'`);
                return true;
            }
            if (!knownPrefixes.has(prefix)) {
                log.warn(`unknown feature '${prefix}' in message '${msg.t}'`);
                return true;
            }
            for (const entry of entries) {
                if (entry.prefix !== prefix && !entry.watches.includes(prefix))
                    continue;
                try {
                    entry.instance?.onMessage?.(msg);
                } catch (e) {
                    log.error(`feature '${entry.prefix}' failed in onMessage(${msg.t}): ${e?.message ?? e}`);
                }
            }
            return true;
        },

        onClientReady() {
            for (const entry of entries) {
                try {
                    entry.instance?.onClientReady?.();
                } catch (e) {
                    log.error(`feature '${entry.prefix}' failed in onClientReady: ${e?.message ?? e}`);
                }
            }
        },

        destroy() {
            for (let i = entries.length - 1; i >= 0; i--) {
                const entry = entries[i];
                try {
                    entry.instance?.destroy?.();
                } catch (e) {
                    log.error(`feature '${entry.prefix}' failed in destroy: ${e?.message ?? e}`);
                }
            }
            entries.length = 0;
        },

        get(prefix) {
            return entries.find(e => e.prefix === prefix)?.instance ?? null;
        },
    };
}

function prefixedLog(log, prefix) {
    return {
        debug: msg => log.debug(`${prefix}: ${msg}`),
        info: msg => log.info(`${prefix}: ${msg}`),
        warn: msg => log.warn(`${prefix}: ${msg}`),
        error: msg => log.error(`${prefix}: ${msg}`),
    };
}
