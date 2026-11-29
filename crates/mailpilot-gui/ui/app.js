// MailPilot Desktop, phase 0. All text is set with textContent (never as HTML).
'use strict';
(async () => {
  const { invoke } = window.__TAURI__.core;
  try {
    const s = await invoke('app_status');
    document.getElementById('version').textContent = 'Versie ' + s.version;
    if (!s.trusted && s.reason) {
      const b = document.getElementById('banner');
      b.textContent = s.reason;
      b.hidden = false;
    }
  } catch (e) {
    document.getElementById('version').textContent = 'Status niet beschikbaar.';
  }
})();
