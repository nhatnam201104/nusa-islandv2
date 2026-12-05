// Danh sách feature phía extension, cố định 4 dòng dành sẵn cho Mốc 2–5 (nền chung Ghi chú T8).
// Các nhánh feature chỉ sửa file riêng của mình, không sửa file này.

import * as media from './media.js';
import * as system from './system.js';
import * as clipboard from './clipboard.js';
import * as lockscreen from './lockscreen.js';

export const FEATURES = [media, system, clipboard, lockscreen];
