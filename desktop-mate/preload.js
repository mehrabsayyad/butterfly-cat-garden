const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('mateAPI', {
  ready: () => ipcRenderer.send('mate:ready'),
  setInteractive: (v) => ipcRenderer.send('mate:setInteractive', !!v),
  saveCollection: (data) => ipcRenderer.send('mate:saveCollection', data),
  onInit: (cb) => ipcRenderer.on('mate:init', (_e, payload) => cb(payload)),
  onCollection: (cb) => ipcRenderer.on('mate:collection', (_e, data) => cb(data)),
  onCommand: (cb) => ipcRenderer.on('mate:command', (_e, cmd) => cb(cmd))
});
