const { app, BrowserWindow, Tray, Menu, nativeImage, dialog, screen, ipcMain, powerMonitor } = require('electron');
const path = require('path');
const fs = require('fs');
const zlib = require('zlib');

let win = null;
let tray = null;
let paused = false;
let hidden = false;
let currentCollection = null;

const DISCOVERY = [];
for (let i = 0; i < 256; i++) {
  let c = i;
  for (let k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
  DISCOVERY[i] = c ^ 0xffffffff;
}
function crc32(buf) {
  let crc = 0xffffffff;
  for (let i = 0; i < buf.length; i++) crc = DISCOVERY[(crc ^ buf[i]) & 0xff] ^ (crc >>> 8);
  return (crc ^ 0xffffffff) >>> 0;
}
function pngChunk(type, data) {
  const len = Buffer.alloc(4); len.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
  const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(body));
  return Buffer.concat([len, body, crc]);
}
function makeTrayIconPng(size) {
  const s = size || 32;
  const raw = Buffer.alloc((s * 4 + 1) * s);
  const wing = (x, y, cx, cy, rx, ry) => {
    const dx = (x - cx) / rx, dy = (y - cy) / ry;
    return dx * dx + dy * dy < 1;
  };
  for (let y = 0; y < s; y++) {
    const row = y * (s * 4 + 1);
    raw[row] = 0;
    for (let x = 0; x < s; x++) {
      const o = row + 1 + x * 4;
      let r = 0, g = 0, b = 0, a = 0;
      const left = wing(x, y, s * 0.28, s * 0.4, s * 0.26, s * 0.22) || wing(x, y, s * 0.3, s * 0.66, s * 0.22, s * 0.17);
      const right = wing(x, y, s * 0.72, s * 0.4, s * 0.26, s * 0.22) || wing(x, y, s * 0.7, s * 0.66, s * 0.22, s * 0.17);
      if (left || right) { r = 246; g = 140; b = 60; a = 255; }
      if (Math.abs(x - s / 2) < s * 0.05 && y > s * 0.22 && y < s * 0.82) { r = 40; g = 32; b = 44; a = 255; }
      if (Math.hypot(x - s / 2, y - s * 0.2) < s * 0.07) { r = 40; g = 32; b = 44; a = 255; }
      raw[o] = r; raw[o + 1] = g; raw[o + 2] = b; raw[o + 3] = a;
    }
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(s, 0); ihdr.writeUInt32BE(s, 4);
  ihdr[8] = 8; ihdr[9] = 6;
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    pngChunk('IHDR', ihdr),
    pngChunk('IDAT', zlib.deflateSync(raw)),
    pngChunk('IEND', Buffer.alloc(0))
  ]);
}
function trayAlive() {
  try { return !!(tray && !tray.isDestroyed()); } catch (e) { return false; }
}
function trayIcon() {
  try {
    const p = path.join(app.getPath('userData'), 'tray-icon.png');
    fs.writeFileSync(p, makeTrayIconPng(32));
    const img = nativeImage.createFromPath(p);
    if (img && !img.isEmpty()) return img;
  } catch (e) { /* fall through to embedded buffer */ }
  try {
    const img = nativeImage.createFromBuffer(makeTrayIconPng(32));
    if (img && !img.isEmpty()) return img;
  } catch (e) { /* last resort below */ }
  return nativeImage.createFromDataURL('data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg==');
}
function ensureTray() {
  if (trayAlive()) return tray;
  try {
    tray = new Tray(trayIcon());
    tray.setToolTip('پروانه‌های باغ — روی دسکتاپ');
    tray.on('click', () => { hidden = !hidden; applyVisibility(); buildTrayMenu(); });
    buildTrayMenu();
    return tray;
  } catch (e) {
    tray = null;
    return null;
  }
}

function candidatePaths() {
  const list = [];
  if (process.env.PORTABLE_EXECUTABLE_DIR) list.push(path.join(process.env.PORTABLE_EXECUTABLE_DIR, 'garden-collection.json'));
  list.push(path.join(path.dirname(process.execPath), 'garden-collection.json'));
  list.push(path.join(app.getPath('userData'), 'collection.json'));
  list.push(path.join(app.getAppPath(), 'garden-collection.json'));
  try { list.push(path.join(app.getPath('documents'), 'ButterflyGarden', 'garden-collection.json')); } catch (e) {}
  return list;
}
function readCollection() {
  for (const p of candidatePaths()) {
    try {
      if (fs.existsSync(p)) {
        const data = JSON.parse(fs.readFileSync(p, 'utf8'));
        if (data && Array.isArray(data.species)) { currentCollection = data; return data; }
      }
    } catch (e) { /* try next */ }
  }
  return null;
}
function saveCollection(data) {
  try {
    const p = path.join(app.getPath('userData'), 'collection.json');
    fs.writeFileSync(p, JSON.stringify(data, null, 2));
    currentCollection = data;
    return true;
  } catch (e) { return false; }
}
function sendToRenderer(channel, payload) {
  if (win && !win.isDestroyed()) win.webContents.send(channel, payload);
}
function buildTrayMenu() {
  const items = [
    {
      label: hidden ? 'نمایش پروانه‌ها و گربه' : 'پنهان کردن',
      click: () => { hidden = !hidden; applyVisibility(); buildTrayMenu(); }
    },
    {
      label: paused ? 'ادامه‌ی پرواز' : 'مکث',
      click: () => { paused = !paused; sendToRenderer('mate:command', { action: 'pause', value: paused }); buildTrayMenu(); }
    },
    { label: 'یه پروانه‌ی تازه بیار', click: () => { hidden = false; paused = false; applyVisibility(); sendToRenderer('mate:command', { action: 'spawn' }); buildTrayMenu(); } },
    { label: 'نوازش گربه', click: () => { hidden = false; applyVisibility(); sendToRenderer('mate:command', { action: 'pet' }); } },
    { type: 'separator' },
    { label: 'وارد کردن فایل کالکشن باغ…', click: importCollectionDialog },
    { label: 'درباره', click: showAbout },
    { type: 'separator' },
    { label: 'خروج', click: () => app.quit() }
  ];
  if (trayAlive()) tray.setContextMenu(Menu.buildFromTemplate(items));
}
function applyVisibility() {
  if (!win || win.isDestroyed()) return;
  if (hidden) win.hide(); else { win.showInactive(); win.setIgnoreMouseEvents(true, { forward: true }); }
}
async function importCollectionDialog() {
  const res = await dialog.showOpenDialog({
    title: 'فایل کالکشن باغ را انتخاب کن',
    properties: ['openFile'],
    filters: [{ name: 'Garden collection', extensions: ['json'] }]
  });
  if (res.canceled || !res.filePaths.length) return;
  try {
    const data = JSON.parse(fs.readFileSync(res.filePaths[0], 'utf8'));
    if (!data || !Array.isArray(data.species)) throw new Error('bad file');
    saveCollection(data);
    sendToRenderer('mate:collection', data);
    if (trayAlive()) tray.displayBalloon({ title: 'کالکشن بارگذاری شد', content: 'پروانه‌های باغ ' + data.species.length + ' گونه روی دسکتاپ پرواز می‌کنن.' });
  } catch (e) {
    dialog.showErrorBox('خطا', 'این فایل کالکشن معتبر نیست. فایل garden-collection.json دانلودشده از باغ را انتخاب کن.');
  }
}
function showAbout() {
  const n = currentCollection && Array.isArray(currentCollection.species) ? currentCollection.species.length : 0;
  dialog.showMessageBox({
    type: 'info',
    title: 'Butterfly Garden Mate',
    message: 'پروانه‌های باغ روی دسکتاپ',
    detail: 'گونه‌های موجود در کالکشن: ' + n + '\n\nروی گربه کلیک کن تا نوازش بشه؛ کلیک‌ها از بقیه‌ی صفحه رد می‌شن و به برنامه‌های زیر می‌رسن.\nبرای خروج از آیکون سینی (کنار ساعت ویندوز) گزینه‌ی خروج را بزن.'
  });
}

function createWindow() {
  const display = screen.getPrimaryDisplay();
  const b = display.bounds;
  win = new BrowserWindow({
    x: b.x, y: b.y, width: b.width, height: b.height,
    transparent: true,
    frame: false,
    fullscreen: false,
    resizable: false,
    movable: false,
    minimizable: false,
    maximizable: false,
    closable: false,
    focusable: false,
    skipTaskbar: true,
    alwaysOnTop: true,
    hasShadow: false,
    backgroundColor: '#00000000',
    show: false,
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false
    }
  });
  win.setAlwaysOnTop(true, 'screen-saver');
  win.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true });
  win.setIgnoreMouseEvents(true, { forward: true });
  win.webContents.on('render-process-gone', (_e, details) => {
    try {
      dialog.showErrorBox('Butterfly Garden Mate', 'صفحه‌ی پروانه‌ها کرش کرد (' + (details && details.reason ? details.reason : 'نامشخص') + ').\n\nبرنامه را یک‌بار دیگر اجرا کن؛ اگر باز هم تکرار شد، فایل exe را دوباره از Actions دانلود کن.');
    } catch (_) {}
  });
  win.webContents.on('did-fail-load', (_e, code, desc) => {
    try {
      dialog.showErrorBox('Butterfly Garden Mate', 'صفحه بارگذاری نشد (' + code + ' ' + desc + ').\n\nفایل exe خراب دانلود شده؛ دوباره از Actions دانلودش کن.');
    } catch (_) {}
  });
  win.loadFile(path.join(__dirname, 'renderer', 'index.html'));
  win.once('ready-to-show', () => { win.showInactive(); });
  win.webContents.on('did-finish-load', () => sendInit());
  win.on('closed', () => { win = null; });
}
function sendInit() {
  const display = screen.getPrimaryDisplay();
  sendToRenderer('mate:init', {
    bounds: display.bounds,
    workArea: display.workArea,
    scaleFactor: display.scaleFactor || 1,
    collection: readCollection()
  });
}

ipcMain.on('mate:ready', () => sendInit());
ipcMain.on('mate:setInteractive', (_e, v) => {
  if (win && !win.isDestroyed()) win.setIgnoreMouseEvents(!v, { forward: true });
});
ipcMain.on('mate:saveCollection', (_e, data) => {
  if (data && Array.isArray(data.species)) { saveCollection(data); sendToRenderer('mate:collection', data); }
});

const gotLock = app.requestSingleInstanceLock();
if (!gotLock) {
  app.quit();
} else {
  process.on('uncaughtException', (err) => {
    try {
      dialog.showErrorBox('Butterfly Garden Mate', 'خطایی رخ داد ولی برنامه ادامه می‌ده:\n\n' + (err && err.message ? err.message : String(err)));
    } catch (_) {}
    try { ensureTray(); } catch (_) {}
  });
  process.on('unhandledRejection', (err) => {
    try {
      dialog.showErrorBox('Butterfly Garden Mate', 'خطایی رخ داد ولی برنامه ادامه می‌ده:\n\n' + (err && err.message ? err.message : String(err)));
    } catch (_) {}
  });
  app.on('second-instance', () => {
    try { if (trayAlive()) tray.displayBalloon({ title: 'Butterfly Garden Mate', content: 'قبلاً باز شده — از همین آیکون مدیریت می‌شود.' }); } catch (e) {}
    if (win && !win.isDestroyed()) { hidden = false; applyVisibility(); }
  });
  app.whenReady().then(() => {
    try {
      currentCollection = readCollection();
      ensureTray();
      createWindow();
    } catch (e) {
      try {
        dialog.showErrorBox('Butterfly Garden Mate', 'برنامه نتوانست شروع شود:\n\n' + (e && e.message ? e.message : String(e)) + '\n\nاگر پروانه‌ها را نمی‌بینی، مطمئن شو برنامه آنتی‌ویروس فایل را مسدود نکرده باشد و یک‌بار دیگر اجرا کن.');
      } catch (_) {}
    }
    screen.on('display-metrics-changed', () => {
      if (!win || win.isDestroyed()) return;
      const b = screen.getPrimaryDisplay().bounds;
      win.setBounds(b);
      sendInit();
    });
    screen.on('display-added', sendInit);
    screen.on('display-removed', sendInit);
    powerMonitor.on('screen-lock', () => { if (win && !win.isDestroyed()) win.hide(); });
    powerMonitor.on('unlock-screen', () => { if (!hidden) applyVisibility(); });
  });
  app.on('window-all-closed', () => { /* tray app stays running */ });
  app.on('before-quit', () => { try { if (trayAlive()) tray.destroy(); } catch (e) {} });
}
