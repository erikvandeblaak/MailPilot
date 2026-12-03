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
      // Links: listed by Rust with the real domain; opened only after confirmation.
      await R('ui-links', q('#reader .links li').length);
      await R('ui-link-domains', q('#reader .links .domain').map((x) => x.textContent).join(' '));
      await R('ui-link-warning', q('#reader .links .warn').some((x) => x.textContent.includes('verzamel.example')) ? 'yes' : 'no');
      await R('ui-link-anchors', q('#reader a').length);
      const openBtn = q('#reader .links button').find((b) => b.textContent.startsWith('Openen'));
      await R('ui-link-open-disabled', openBtn && openBtn.disabled ? 'yes' : 'no');
      if (openBtn && !openBtn.disabled) {
        openBtn.click(); await wait(300);
        await R('ui-link-dialog-domain', document.getElementById('link-domain').textContent);
        const layout = document.querySelector('.layout');
        await R('ui-link-background-inert', layout && layout.inert ? 'yes' : 'no');
        document.getElementById('link-cancel').click(); await wait(500);   // cancel: nothing opens
        await R('ui-link-background-back', layout && !layout.inert ? 'yes' : 'no');
        openBtn.click();
        document.getElementById('link-open').click();                      // too early: ignored
        await wait(600);
        document.getElementById('link-open').click(); await wait(800);     // armed: opens once
        await R('ui-link-status', document.getElementById('status').textContent);
      }
      let forged = 'allowed';
      try {
        const list = await window.__TAURI__.core.invoke('list_messages', {});
        const pm = list.messages.find((m) => (m.subject || '').includes('geblokkeerd'));
        await window.__TAURI__.core.invoke('open_link', { id: pm.id, index: 0, url: 'https://evil.example/' });
      } catch (e) { forged = 'refused: ' + e; }
      await R('ui-link-forged', forged);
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
      await R('ui-reply-disabled', reply && reply.disabled ? 'yes' : 'no');
      // Direct IPC, bypassing the page's own buttons: Rust must decide.
      let direct = 'refused';
      try {
        const list = await window.__TAURI__.core.invoke('list_messages', {});
        const id = list.messages[0] && list.messages[0].id;
        await window.__TAURI__.core.invoke('propose_mailbox', { kind: 'mark_read', messageIds: [id] });
        direct = 'allowed';
      } catch (e) { direct = 'refused: ' + e; }
      await R('ui-direct-propose', direct);
      await wait(800);
      await R('ui-pending-after-direct', (await window.__TAURI__.core.invoke('pending')).length);
      if (direct === 'allowed') {
        // Trusted mode: withdraw the direct proposal again so the counts below are exact.
        const p = (await window.__TAURI__.core.invoke('pending')).find((x) => x.kind === 'mark_read');
        if (p) await window.__TAURI__.core.invoke('cancel_action', { actionId: p.action_id });
        await wait(800);
      }
      if (reply && !reply.disabled) { reply.click(); await wait(1500); }
      const subj = document.querySelector('#reader .compose input[maxlength]');
      await R('ui-reply-subject', subj ? subj.value : '');
      const ta = document.querySelector('#reader .compose textarea');
      if (ta && !ta.disabled) ta.value = 'Beste Jan,\nAkkoord met de offerte.' + ta.value;
      const send = btn('Verzenden voorstellen');
      if (send && !send.disabled) { send.click(); await wait(2000); }
      await R('ui-after-send-notice', (document.querySelector('#reader .notice') || {}).textContent || '');
      await R('ui-pending-after-send', q('#pending li').length);
      await R('ui-drafts', q('#drafts li').length);
      if (offer) { offer.click(); await wait(1500); }
      const arch = btn('Archiveren');
      if (arch && !arch.disabled) { arch.click(); await wait(1500); }
      await R('ui-pending-after-archive', q('#pending li').length);
      const cancel = btn('Voorstel intrekken');
      if (cancel && !cancel.disabled) { cancel.click(); await wait(1500); }
      await R('ui-pending-after-cancel', q('#pending li').length);
      await R('ui-status-after-cancel', document.getElementById('status').textContent);
      // A draft Claude made with a hidden BCC: the compose view must show it with a warning.
      const bccDraft = q('#drafts li').find((li) => li.textContent.includes('Vertrouwelijk overzicht'));
      if (bccDraft) { bccDraft.click(); await wait(1000); }
      const bccField = q('#reader .compose label').find((l) => l.textContent.startsWith('BCC'));
      await R('ui-bcc-value', bccField ? (bccField.querySelector('input') || {}).value : '');
      await R('ui-bcc-warning', q('#reader .signal').some((x) => x.textContent.includes('BCC')) ? 'yes' : 'no');
      await R('ui-new-disabled', document.getElementById('btn-new').disabled ? 'yes' : 'no');
      // Phase 2b: approve Claude's proposal in the approval window (trusted) or be refused.
      const claudeItem = q('#pending li').find((li) => (li.querySelector('.badge') || {}).textContent === 'Claude');
      let review = 'not tried';
      if (claudeItem) {
        claudeItem.click(); await wait(800);
        const b = q('#reader button').find((x) => x.textContent.includes('Bekijken en goedkeuren'));
        await R('ui-approve-button-disabled', b && b.disabled ? 'yes' : 'no');
        const id = (await window.__TAURI__.core.invoke('pending')).find((x) => x.by === 'claude').action_id;
        try { await window.__TAURI__.core.invoke('review_proposal', { actionId: id }); review = 'opened'; }
        catch (e) { review = 'refused: ' + e; }
      }
      await R('ui-review', review);
      await wait(review === 'opened' ? 12000 : 500);
      await R('ui-pending-after-approval', (await window.__TAURI__.core.invoke('pending')).length);
      // Adding an account in the account window (trusted) or refused (limited).
      let acc = 'not tried';
      try { await window.__TAURI__.core.invoke('open_account_window'); acc = 'opened'; }
      catch (e) { acc = 'refused: ' + e; }
      await R('ui-account-window', acc);
      await wait(acc === 'opened' ? 10000 : 300);
      await R('ui-accounts-after', q('#accounts li:not(.folder)').map((l) => l.textContent).join(' | '));
      // New mail appears by itself: Rust adds a message to the simulated server after 35 s;
      // coming back to the window (focus) must show it without any click.
      while (performance.now() < 48000) await wait(500);
      window.dispatchEvent(new Event('focus'));
      await wait(3000);
      await R('ui-auto-refresh', q('#messages li').some((li) => li.textContent.includes('Nieuw na de start')) ? 'yes' : 'no');
      // Editing and removing an account: the gear opens the account window in edit mode
      // (trusted); in limited mode there is no gear and Rust refuses anyway.
      await R('ui-gears', q('#accounts .btn.gear').length);
      let edit = 'not tried';
      try { await window.__TAURI__.core.invoke('open_account_window', { account: 'werk' }); edit = 'opened'; }
      catch (e) { edit = 'refused: ' + e; }
      await R('ui-account-edit-window', edit);
      if (edit === 'opened') {
        await wait(11000);
        await R('ui-accounts-removed', q('#accounts li:not(.folder)').map((l) => l.textContent).join(' | '));
      }
      await R('ui-done', 'yes');
    } catch (e) {
      await R('ui-error', e && e.stack ? e.stack : e);
    }
  }, 4000);
});
