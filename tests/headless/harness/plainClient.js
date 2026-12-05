// Cửa sổ app thường (plainWindow.py) để thử fullscreen. Spawn qua Meta.WaylandClient để nhận diện cửa sổ.

import Gio from 'gi://Gio';
import Meta from 'gi://Meta';

export class PlainClient {
    constructor(scriptPath, args = []) {
        const launcher = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.NONE});
        try {
            this._client = Meta.WaylandClient.new_subprocess(global.context, launcher,
                ['python3', '-I', scriptPath, ...args]);
        } finally {
            launcher.close();
        }
        this.window = null;
        this._createdId = global.display.connect('window-created', (_d, win) => {
            if (this._client.owns_window(win))
                this.window = win;
        });
    }

    /** Đã có cửa sổ và đã vẽ khung đầu. */
    isShown() {
        return Boolean(this.window?.get_compositor_private()?.mapped);
    }

    destroy() {
        global.display.disconnect(this._createdId);
        this._client.get_subprocess()?.force_exit();
        this.window = null;
    }
}
