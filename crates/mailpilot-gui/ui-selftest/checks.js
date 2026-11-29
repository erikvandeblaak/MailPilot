// UI self-test (feature `selftest`, `--selftest-ui` only): injected by Rust as an
// initialization script into the real app page. Never part of a release build (not in ui/).
'use strict';
window.addEventListener('DOMContentLoaded', () => {
  setTimeout(async () => {
    const R = (w, d) => window.__TAURI__.core.invoke('selftest_report', { what: w, detail: String(d) });
    const q = (s) => [...document.querySelectorAll(s)];
    const wait = (ms) => new Promise((r) => setTimeout(r, ms));
    try {
      await R('ui-accounts', q('#accounts li:not(.folder)').length);
      await R('ui-folders', q('#accounts li.folder').length);
      await R('ui-messages', q('#messages li').length);
      await R('ui-list-imgs', q('#messages img').length);
      const hostile = q('#messages li').find((li) => li.textContent.includes('<img src=x'));
      await R('ui-hostile-literal', hostile ? 'yes' : 'no');
      const phish = q('#messages li').find((li) => li.textContent.includes('Uw account wordt geblokkeerd'));
      if (phish) { phish.click(); await wait(1500); }
      await R('ui-reader-title', (document.querySelector('#reader h1') || {}).textContent);
      await R('ui-signals', q('#reader .signal').length);
      if (hostile) { hostile.click(); await wait(1500); }
      await R('ui-reader-imgs', q('#reader img').length);
      const body = (document.querySelector('#reader .body') || {}).textContent || '';
      await R('ui-hostile-body-literal', body.includes('<script>') ? 'yes' : 'no');
      await R('ui-executed', window.__mp === 1 ? 'yes' : 'no');
      await R('ui-pending', q('#pending li').length);
      await R('ui-pending-badge', (document.querySelector('#pending .badge') || {}).textContent);
      await R('ui-activity', q('#activity li').map((l) => l.textContent).join(' | '));
      const first = q('#pending li')[0];
      if (first) { first.click(); await wait(800); }
      await R('ui-action-preview', document.querySelector('#reader .preview') ? 'yes' : 'no');
      await R('ui-chip-mode', document.getElementById('chip-mode').textContent);

      // Phase 2a: reply -> propose send; archive proposal; withdraw it. Nothing may be sent.
      const offer = q('#messages li').find((li) => li.textContent.includes('Offerte dakwerk'));
      if (offer) { offer.click(); await wait(1500); }
      const btn = (t) => q('#reader button').find((b) => b.textContent.includes(t));
      const reply = btn('Antwoorden');
      if (reply) { reply.click(); await wait(1500); }
      const subj = document.querySelector('#reader .compose input[maxlength]');
      await R('ui-reply-subject', subj ? subj.value : '');
      const ta = document.querySelector('#reader .compose textarea');
      if (ta) ta.value = 'Beste Jan,\nAkkoord met de offerte.' + ta.value;
      const send = btn('Verzenden voorstellen');
      if (send) { send.click(); await wait(2000); }
      await R('ui-after-send-notice', (document.querySelector('#reader .notice') || {}).textContent || '');
      await R('ui-pending-after-send', q('#pending li').length);
      await R('ui-drafts', q('#drafts li').length);
      if (offer) { offer.click(); await wait(1500); }
      const arch = btn('Archiveren');
      if (arch) { arch.click(); await wait(1500); }
      await R('ui-pending-after-archive', q('#pending li').length);
      const cancel = btn('Voorstel intrekken');
      if (cancel) { cancel.click(); await wait(1500); }
      await R('ui-pending-after-cancel', q('#pending li').length);
      await R('ui-status-after-cancel', document.getElementById('status').textContent);
      await R('ui-done', 'yes');
    } catch (e) {
      await R('ui-error', e && e.stack ? e.stack : e);
    }
  }, 4000);
});
