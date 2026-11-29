// UI self-test (feature `selftest`, `--selftest-ui` only): runs in the account window. Fills
// in a fictitious account and submits; Rust records the outcome (this window cannot report
// through IPC itself: only `account_add` is in its capability).
'use strict';
window.addEventListener('DOMContentLoaded', () => {
  setTimeout(() => {
    const set = (id, v) => { const e = document.getElementById(id); if (e) e.value = v; };
    set('email', 'erik@werk.example');
    set('password', 'fictief-testwachtwoord-1');
    set('imap-host', 'mail.werk.example');
    set('sender-name', 'Erik Test');
    set('id', 'werk');
    set('display-name', 'Werk');
    const b = document.getElementById('btn-add');
    if (b) b.click();
  }, 2000);
});
