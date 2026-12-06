// Danh sách feature phía extension (nền chung Ghi chú T8).
// Các nhánh feature chỉ sửa file riêng của mình, không sửa file này.

import * as calendar from './calendar.js';
import * as clipboard from './clipboard.js';
import * as lockscreen from './lockscreen.js';
import * as media from './media.js';
import * as notifications from './notifications.js';
import * as system from './system.js';
import * as tray from './tray.js';

export const FEATURES = [media, system, clipboard, lockscreen, calendar, tray, notifications];
