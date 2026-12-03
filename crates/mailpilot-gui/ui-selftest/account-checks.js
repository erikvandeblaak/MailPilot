// UI self-test (feature `selftest`, `--selftest-ui` only): runs in the account window.
// Add mode: fills in a fictitious account, submits, and closes the window again.
// Edit mode: changes the sender name, saves, then removes the account through the
// two-step confirmation. Rust records the outcomes (this window cannot report through IPC
// itself: only the account commands are in its capability).
'use strict';
window.addEventListener('DOMContentLoaded', () => {
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const $ = (id) => document.getElementById(id);
  const closeSelf = () => window.__TAURI__.core.invoke('close_self').catch(() => {});
  setTimeout(async () => {
    const editing = !$('danger').hidden;
    if (!editing) {
      const set = (id, v) => { const e = $(id); if (e) e.value = v; };
      set('email', 'erik@werk.example');
      set('password', 'fictief-testwachtwoord-1');
      set('imap-host', 'mail.werk.example');
      set('sender-name', 'Erik Test');
      set('id', 'werk');
      set('display-name', 'Werk');
      $('btn-add').click();
      await wait(6000);
      closeSelf();
      return;
    }
    // Edit: the stored settings are shown (never a password).
    if ($('email').value !== 'erik@werk.example' || $('password').value !== '') return;
    $('sender-name').value = 'Erik Gewijzigd';
    $('btn-add').click();
    await wait(3000);
    $('btn-remove').click();
    await wait(500);
    $('btn-remove-yes').click();
    await wait(2500);
    closeSelf();
  }, 2000);
});
