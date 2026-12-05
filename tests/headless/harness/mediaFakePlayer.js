// Trình phát MPRIS2 giả trên session bus riêng của headless (Mốc 2, T11).
// Hỗ trợ nhiều instance (vd. `org.mpris.MediaPlayer2.nusatest` và `org.mpris.MediaPlayer2.nusatest2`),
// ảnh bìa PNG cục bộ trong `/tmp` (`file://`), ghi nhận mọi lệnh nhận được và phát tín hiệu chuẩn MPRIS2.

import GdkPixbuf from 'gi://GdkPixbuf';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

const OBJECT_PATH = '/org/mpris/MediaPlayer2';
const IFACE_ROOT = 'org.mpris.MediaPlayer2';
const IFACE_PLAYER = 'org.mpris.MediaPlayer2.Player';
const IFACE_PROPS = 'org.freedesktop.DBus.Properties';

const ROOT_XML = `
<node>
  <interface name="org.mpris.MediaPlayer2">
    <method name="Raise"/>
    <method name="Quit"/>
    <property name="CanQuit" type="b" access="read"/>
    <property name="CanRaise" type="b" access="read"/>
    <property name="HasTrackList" type="b" access="read"/>
    <property name="Identity" type="s" access="read"/>
    <property name="DesktopEntry" type="s" access="read"/>
    <property name="SupportedUriSchemes" type="as" access="read"/>
    <property name="SupportedMimeTypes" type="as" access="read"/>
  </interface>
</node>`;

const PLAYER_XML = `
<node>
  <interface name="org.mpris.MediaPlayer2.Player">
    <method name="Next"/>
    <method name="Previous"/>
    <method name="Pause"/>
    <method name="PlayPause"/>
    <method name="Stop"/>
    <method name="Play"/>
    <method name="Seek">
      <arg type="x" direction="in" name="Offset"/>
    </method>
    <method name="SetPosition">
      <arg type="o" direction="in" name="TrackId"/>
      <arg type="x" direction="in" name="Position"/>
    </method>
    <method name="OpenUri">
      <arg type="s" direction="in" name="Uri"/>
    </method>
    <signal name="Seeked">
      <arg type="x" name="Position"/>
    </signal>
    <property name="PlaybackStatus" type="s" access="read"/>
    <property name="LoopStatus" type="s" access="read"/>
    <property name="Rate" type="d" access="read"/>
    <property name="Shuffle" type="b" access="readwrite"/>
    <property name="Metadata" type="a{sv}" access="read"/>
    <property name="Volume" type="d" access="readwrite"/>
    <property name="Position" type="x" access="read"/>
    <property name="MinimumRate" type="d" access="read"/>
    <property name="MaximumRate" type="d" access="read"/>
    <property name="CanGoNext" type="b" access="read"/>
    <property name="CanGoPrevious" type="b" access="read"/>
    <property name="CanPlay" type="b" access="read"/>
    <property name="CanPause" type="b" access="read"/>
    <property name="CanSeek" type="b" access="read"/>
    <property name="CanControl" type="b" access="read"/>
  </interface>
</node>`;

/** Tạo ảnh PNG tạm trong `/tmp` để làm `mpris:artUrl` (`file://...`). */
function createTempArtPng(tag, rgba = 0xf05a28ff) {
    const path = `/tmp/nusa-media-art-${tag}-${GLib.get_monotonic_time()}.png`;
    const pixbuf = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, true, 8, 48, 48);
    pixbuf.fill(rgba);
    pixbuf.savev(path, 'png', [], []);
    return path;
}

function removeFileQuietly(path) {
    if (!path)
        return;
    try {
        Gio.File.new_for_path(path).delete(null);
    } catch {
        // Bỏ qua nếu file đã bị xoá trước đó.
    }
}

export class FakeMprisPlayer {
    /**
     * @param {object} [opts]
     * @param {string} [opts.instance='nusatest'] Hậu tố tên bus `org.mpris.MediaPlayer2.<instance>`.
     * @param {string} [opts.busName] Tên bus đầy đủ (ghi đè `instance` nếu truyền).
     * @param {string} [opts.identity='Nusa Test Player'] Tên hiển thị MPRIS2.
     * @param {'Playing'|'Paused'|'Stopped'} [opts.status='Playing']
     * @param {string} [opts.trackId='/org/mpris/MediaPlayer2/Track/1']
     * @param {string} [opts.title='Nusa Test Track']
     * @param {string[]} [opts.artist=['Nusa Artist']]
     * @param {string} [opts.album='Nusa Album']
     * @param {number} [opts.lengthMs=200000]
     * @param {number} [opts.positionMs=10000]
     * @param {number} [opts.rate=1.0]
     * @param {boolean} [opts.shuffle=false]
     * @param {number} [opts.artRgba=0xf05a28ff] Màu PNG giả.
     * @param {string|null} [opts.artUrl] URL ảnh tuỳ chọn; mặc định tạo PNG tạm trong `/tmp`.
     */
    constructor(opts = {}) {
        const instance = opts.instance ?? 'nusatest';
        this.busName = opts.busName ?? `${IFACE_ROOT}.${instance}`;
        this._instance = instance;
        this._identity = opts.identity ?? 'Nusa Test Player';

        this._status = opts.status ?? 'Playing';
        this._rate = opts.rate ?? 1.0;
        this._shuffle = Boolean(opts.shuffle ?? false);
        this._volume = 1.0;

        this._trackId = opts.trackId ?? '/org/mpris/MediaPlayer2/Track/1';
        this._title = opts.title ?? 'Nusa Test Track';
        this._artist = Array.isArray(opts.artist) ? [...opts.artist] : [String(opts.artist ?? 'Nusa Artist')];
        this._album = opts.album ?? 'Nusa Album';
        this._lengthUs = Math.max(0, Math.round((opts.lengthMs ?? 200000) * 1000));
        this._positionUs = Math.max(0, Math.round((opts.positionMs ?? 10000) * 1000));
        this._positionUpdatedAtUs = GLib.get_monotonic_time();

        this._canPlay = opts.canPlay ?? true;
        this._canPause = opts.canPause ?? true;
        this._canNext = opts.canNext ?? true;
        this._canPrev = opts.canPrev ?? true;
        this._canSeek = opts.canSeek ?? true;
        this._canControl = opts.canControl ?? true;

        this._tempFiles = [];
        if (opts.artUrl !== undefined) {
            this._artUrl = opts.artUrl;
        } else {
            const artPath = createTempArtPng(instance, opts.artRgba ?? 0xf05a28ff);
            this._tempFiles.push(artPath);
            this._artUrl = `file://${artPath}`;
        }

        this.commands = [];
        this._conn = null;
        this._ownerId = 0;
        this._rootObj = null;
        this._playerObj = null;
        this._destroyed = false;
    }

    get artUrl() {
        return this._artUrl;
    }

    get status() {
        return this._status;
    }

    get commandsReceived() {
        return this.commands;
    }

    clearCommands() {
        this.commands.length = 0;
    }

    /** Kết nối riêng tới session bus, đăng ký tên và export đủ 2 interface MPRIS2 + Properties. */
    async start() {
        if (this._ownerId)
            return;
        this._destroyed = false;
        this._buildExportedObjects();

        const address = Gio.dbus_address_get_for_bus_sync(Gio.BusType.SESSION, null);
        const conn = await new Promise((resolve, reject) => {
            Gio.DBusConnection.new_for_address(
                address,
                Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
                null,
                null,
                (_src, res) => {
                    try {
                        resolve(Gio.DBusConnection.new_for_address_finish(res));
                    } catch (e) {
                        reject(e);
                    }
                },
            );
        });
        if (this._destroyed) {
            try {
                conn.close(null, null);
            } catch {
                // Bỏ qua.
            }
            return;
        }

        this._conn = conn;
        this._rootObj.export(conn, OBJECT_PATH);
        this._playerObj.export(conn, OBJECT_PATH);

        await new Promise((resolve, reject) => {
            let settled = false;
            this._ownerId = Gio.bus_own_name_on_connection(
                conn,
                this.busName,
                Gio.BusNameOwnerFlags.NONE,
                (_c, _name) => {
                    if (!settled) {
                        settled = true;
                        resolve();
                    }
                },
                (_c, name) => {
                    if (!settled) {
                        settled = true;
                        reject(new Error(`không giữ được tên D-Bus ${name}`));
                    }
                },
            );
        });
    }

    /** Cập nhật `PlaybackStatus` và phát `PropertiesChanged`. */
    setPlaybackStatus(status) {
        this._positionUs = this._currentPositionUs();
        this._positionUpdatedAtUs = GLib.get_monotonic_time();
        this._status = status;
        this.emitPropertiesChanged({
            PlaybackStatus: new GLib.Variant('s', this._status),
        });
    }

    /** Cập nhật thông tin bài hát (và tuỳ chọn trạng thái/vị trí) trong một tín hiệu `PropertiesChanged`. */
    setTrack({trackId, title, artist, album, lengthMs, positionMs, artUrl, status} = {}) {
        if (trackId !== undefined)
            this._trackId = trackId;
        if (title !== undefined)
            this._title = title;
        if (artist !== undefined)
            this._artist = Array.isArray(artist) ? [...artist] : [String(artist)];
        if (album !== undefined)
            this._album = album;
        if (lengthMs !== undefined)
            this._lengthUs = Math.max(0, Math.round(lengthMs * 1000));
        if (positionMs !== undefined) {
            this._positionUs = Math.max(0, Math.round(positionMs * 1000));
            this._positionUpdatedAtUs = GLib.get_monotonic_time();
        }
        if (artUrl !== undefined)
            this._artUrl = artUrl;

        const changed = {
            Metadata: new GLib.Variant('a{sv}', this._buildMetadata()),
        };
        if (status !== undefined) {
            this._status = status;
            changed.PlaybackStatus = new GLib.Variant('s', this._status);
        }
        this.emitPropertiesChanged(changed);
    }

    /** Tạo file ảnh bìa PNG mới trong `/tmp` (tự dọn khi destroy) và trả URL `file://`. */
    createArtFile(rgba = 0x3ddc84ff, tag = 'alt') {
        const artPath = createTempArtPng(`${this._instance}-${tag}`, rgba);
        this._tempFiles.push(artPath);
        return `file://${artPath}`;
    }

    /** Đặt vị trí phát theo mili-giây và tuỳ chọn phát tín hiệu `Seeked`. */
    setPositionMs(positionMs, {emitSeeked = true} = {}) {
        this._positionUs = Math.max(0, Math.min(this._lengthUs || Number.MAX_SAFE_INTEGER, Math.round(positionMs * 1000)));
        this._positionUpdatedAtUs = GLib.get_monotonic_time();
        if (emitSeeked)
            this._emitSeeked(this._positionUs);
    }

    /** Cập nhật các cờ năng lực `Can*` và phát `PropertiesChanged`. */
    setCapabilities({canPlay, canPause, canNext, canPrev, canSeek} = {}) {
        const changed = {};
        if (canPlay !== undefined) {
            this._canPlay = Boolean(canPlay);
            changed.CanPlay = new GLib.Variant('b', this._canPlay);
        }
        if (canPause !== undefined) {
            this._canPause = Boolean(canPause);
            changed.CanPause = new GLib.Variant('b', this._canPause);
        }
        if (canNext !== undefined) {
            this._canNext = Boolean(canNext);
            changed.CanGoNext = new GLib.Variant('b', this._canNext);
        }
        if (canPrev !== undefined) {
            this._canPrev = Boolean(canPrev);
            changed.CanGoPrevious = new GLib.Variant('b', this._canPrev);
        }
        if (canSeek !== undefined) {
            this._canSeek = Boolean(canSeek);
            changed.CanSeek = new GLib.Variant('b', this._canSeek);
        }
        if (Object.keys(changed).length > 0)
            this.emitPropertiesChanged(changed);
    }

    /** Phát tín hiệu `org.freedesktop.DBus.Properties.PropertiesChanged` cho `org.mpris.MediaPlayer2.Player`. */
    emitPropertiesChanged(changed) {
        if (!this._conn || this._destroyed)
            return;
        this._conn.emit_signal(
            null,
            OBJECT_PATH,
            IFACE_PROPS,
            'PropertiesChanged',
            new GLib.Variant('(sa{sv}as)', [IFACE_PLAYER, changed, []]),
        );
    }

    /** Ngừng xuất object, trả tên D-Bus (giả lập player thoát) và xoá ảnh PNG tạm. */
    stop() {
        return this.destroy();
    }

    destroy() {
        if (this._destroyed)
            return;
        this._destroyed = true;

        try {
            this._rootObj?.unexport();
        } catch {
            // Bỏ qua nếu chưa export.
        }
        try {
            this._playerObj?.unexport();
        } catch {
            // Bỏ qua nếu chưa export.
        }
        this._rootObj = null;
        this._playerObj = null;

        if (this._ownerId) {
            Gio.bus_unown_name(this._ownerId);
            this._ownerId = 0;
        }
        if (this._conn) {
            try {
                this._conn.close(null, null);
            } catch {
                // Bỏ qua nếu kết nối đã đóng.
            }
            this._conn = null;
        }

        while (this._tempFiles.length > 0)
            removeFileQuietly(this._tempFiles.pop());
    }

    _record(method, extra = {}) {
        this.commands.push({
            method,
            tsMs: Math.round(GLib.get_monotonic_time() / 1000),
            ...extra,
        });
    }

    _currentPositionUs() {
        if (this._status !== 'Playing')
            return this._positionUs;
        const elapsedUs = Math.max(0, GLib.get_monotonic_time() - this._positionUpdatedAtUs);
        const pos = this._positionUs + Math.round(elapsedUs * this._rate);
        return this._lengthUs > 0 ? Math.min(pos, this._lengthUs) : pos;
    }

    _emitSeeked(positionUs) {
        if (!this._conn || this._destroyed)
            return;
        this._conn.emit_signal(
            null,
            OBJECT_PATH,
            IFACE_PLAYER,
            'Seeked',
            new GLib.Variant('(x)', [positionUs]),
        );
    }

    _buildMetadata() {
        const meta = {
            'xesam:title': new GLib.Variant('s', this._title),
            'xesam:artist': new GLib.Variant('as', this._artist),
            'xesam:album': new GLib.Variant('s', this._album),
        };
        if (this._trackId)
            meta['mpris:trackid'] = new GLib.Variant('o', this._trackId);
        if (this._lengthUs > 0)
            meta['mpris:length'] = new GLib.Variant('x', this._lengthUs);
        if (this._artUrl)
            meta['mpris:artUrl'] = new GLib.Variant('s', this._artUrl);
        return meta;
    }

    _buildExportedObjects() {
        const self = this;

        this._rootObj = Gio.DBusExportedObject.wrapJSObject(ROOT_XML, {
            Raise() {
                self._record('Raise');
            },
            Quit() {
                self._record('Quit');
            },
            get CanQuit() {
                return false;
            },
            get CanRaise() {
                return false;
            },
            get HasTrackList() {
                return false;
            },
            get Identity() {
                return self._identity;
            },
            get DesktopEntry() {
                return self._instance;
            },
            get SupportedUriSchemes() {
                return ['file'];
            },
            get SupportedMimeTypes() {
                return ['audio/mpeg'];
            },
        });

        this._playerObj = Gio.DBusExportedObject.wrapJSObject(PLAYER_XML, {
            Next() {
                self._record('Next');
            },
            Previous() {
                self._record('Previous');
            },
            Pause() {
                self._record('Pause');
                if (self._status !== 'Paused')
                    self.setPlaybackStatus('Paused');
            },
            PlayPause() {
                self._record('PlayPause');
                self.setPlaybackStatus(self._status === 'Playing' ? 'Paused' : 'Playing');
            },
            Stop() {
                self._record('Stop');
                if (self._status !== 'Stopped')
                    self.setPlaybackStatus('Stopped');
            },
            Play() {
                self._record('Play');
                if (self._status !== 'Playing')
                    self.setPlaybackStatus('Playing');
            },
            Seek(offsetUs) {
                const off = Number(offsetUs);
                self._record('Seek', {offsetUs: off, offsetMs: Math.round(off / 1000)});
                const next = Math.max(0, self._currentPositionUs() + Math.round(off));
                self._positionUs = self._lengthUs > 0 ? Math.min(next, self._lengthUs) : next;
                self._positionUpdatedAtUs = GLib.get_monotonic_time();
                self._emitSeeked(self._positionUs);
            },
            SetPosition(trackId, positionUs) {
                const pos = Number(positionUs);
                self._record('SetPosition', {
                    trackId,
                    positionUs: pos,
                    positionMs: Math.round(pos / 1000),
                });
                self._positionUs = Math.max(0, self._lengthUs > 0 ? Math.min(Math.round(pos), self._lengthUs) : Math.round(pos));
                self._positionUpdatedAtUs = GLib.get_monotonic_time();
                self._emitSeeked(self._positionUs);
            },
            OpenUri(uri) {
                self._record('OpenUri', {uri});
            },
            get PlaybackStatus() {
                return self._status;
            },
            get LoopStatus() {
                return 'None';
            },
            get Rate() {
                return self._rate;
            },
            get Shuffle() {
                return self._shuffle;
            },
            set Shuffle(v) {
                const next = Boolean(v);
                self._record('Shuffle', {on: next});
                self._shuffle = next;
                self.emitPropertiesChanged({Shuffle: new GLib.Variant('b', next)});
            },
            get Metadata() {
                return self._buildMetadata();
            },
            get Volume() {
                return self._volume;
            },
            set Volume(v) {
                self._volume = Number(v);
            },
            get Position() {
                return self._currentPositionUs();
            },
            get MinimumRate() {
                return 1.0;
            },
            get MaximumRate() {
                return 1.0;
            },
            get CanGoNext() {
                return self._canNext;
            },
            get CanGoPrevious() {
                return self._canPrev;
            },
            get CanPlay() {
                return self._canPlay;
            },
            get CanPause() {
                return self._canPause;
            },
            get CanSeek() {
                return self._canSeek;
            },
            get CanControl() {
                return self._canControl;
            },
        });
    }
}
