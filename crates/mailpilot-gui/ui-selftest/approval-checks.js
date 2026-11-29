// UI self-test (feature `selftest`, `--selftest-ui` only): runs in the approval window. Types
// a wrong code first (must be refused), then the shown code, and approves. Rust records the
// outcomes; this window cannot report through IPC itself (not in its capability).
'use strict';
window.addEventListener('DOMContentLoaded', () => {
  setTimeout(async () => {
    const wait = (ms) => new Promise((r) => setTimeout(r, ms));
    const code = (document.getElementById('code') || {}).textContent || '';
    const input = document.getElementById('code-input');
    const ok = document.getElementById('btn-approve');
    if (!input || !ok) return;
    input.value = 'ZZZZ' === code.replace(/\s/g, '') ? 'YYYY' : 'ZZZZ';
    ok.click();
    await wait(1500);
    input.value = code.replace(/\s/g, '');
    ok.click();
  }, 2500);
});
