// MailPilot approval window (phase 2b, GUI_DESIGN § 5.7).
// Shows the complete proposal as plain text (textContent only). The code is checked in Rust;
// this page only passes on what the user typed. No one-letter shortcuts, no frames.
'use strict';
(() => {
  const { invoke } = window.__TAURI__.core;
  const $ = (id) => document.getElementById(id);
  // WebView2 ignores window.close() here; Rust closes the calling window.
  const closeSelf = () => invoke('close_self').catch(() => {});
  const fullFmt = new Intl.DateTimeFormat('nl-NL', { dateStyle: 'full', timeStyle: 'short' });
  let done = false;
  let busy = false; // an approval is being executed: never claim otherwise

  function msg(text, kind) {
    const m = $('message');
    m.textContent = text || '';
    m.className = kind || '';
  }
  function finish(text, kind) {
    done = true;
    $('confirm').hidden = true;
    msg(text, kind);
    $('btn-close').hidden = false;
    $('btn-close').focus();
  }
  function row(dl, k, v) {
    const dt = document.createElement('dt'); dt.textContent = k;
    const dd = document.createElement('dd'); dd.textContent = v;
    dl.append(dt, dd);
  }
  function date(iso) { const d = new Date(iso); return isNaN(d) ? '' : fullFmt.format(d); }

  async function load() {
    let v;
    try { v = await invoke('approval_open'); } catch (e) { finish(String(e), 'error'); $('title').textContent = 'Niet beschikbaar'; return; }
    $('title').textContent = v.kind_label;
    const who = v.by === 'you' ? 'Door u voorgesteld'
      : (v.by === 'claude' ? 'Voorgesteld door Claude (MCP)' : 'Voorgesteld door een script of AI-agent (opdrachtregel)');
    $('by').textContent = who;
    const dl = $('facts');
    row(dl, 'Account', v.account);
    row(dl, 'Aangemaakt', date(v.created_at));
    row(dl, 'Verloopt', date(v.expires_at));
    row(dl, 'Controlecode', v.check_code);
    $('preview').textContent = v.preview;
    $('code').textContent = v.code.split('').join(' ');
    $('attempts').textContent = `U hebt ${v.attempts_left} pogingen.`;
    $('btn-approve').textContent = v.kind === 'send' ? 'Goedkeuren en verzenden' : 'Goedkeuren en uitvoeren';
    $('confirm').hidden = false;
    $('code-input').focus();
  }

  $('confirm').addEventListener('submit', async (e) => {
    e.preventDefault();
    if (done) return;
    const btn = $('btn-approve');
    btn.disabled = true;
    busy = true;
    msg('Bezig met goedkeuren en uitvoeren… sluit dit venster niet.');
    try {
      const r = await invoke('approve', { code: $('code-input').value });
      const ok = r.status === 'succeeded';
      finish(`${r.status_label}. ${r.detail}`, ok ? 'ok' : 'error');
      // Only a clear success closes by itself; anything else stays readable.
      if (ok) setTimeout(() => closeSelf(), 4000);
    } catch (err) {
      const text = String(err);
      msg(text, 'error');
      $('code-input').value = '';
      $('code-input').focus();
      if (text.includes('gesloten') || text.includes('geblokkeerd')) finish(text, 'error');
    } finally {
      busy = false;
      btn.disabled = false;
    }
  });
  $('btn-reject').addEventListener('click', async () => {
    if (done) return;
    try { await invoke('reject'); finish('Afgewezen. Er wordt niets uitgevoerd.', 'ok'); setTimeout(() => closeSelf(), 2500); }
    catch (err) { msg(String(err), 'error'); }
  });
  $('btn-close').addEventListener('click', () => closeSelf());

  // No reload, print or context menu; Esc does nothing (no accidental decisions).
  document.addEventListener('keydown', (e) => {
    const k = (e.key || '').toLowerCase();
    if (((e.ctrlKey || e.metaKey) && (k === 'r' || k === 'p')) || e.key === 'F5') e.preventDefault();
  });
  document.addEventListener('contextmenu', (e) => e.preventDefault());

  // If the proposal changes, expires or is handled elsewhere, stop offering it.
  setInterval(async () => {
    if (done || busy) return;
    try {
      const s = await invoke('approval_status');
      if (done || busy) return;
      if (!s.valid) finish(`Dit voorstel is niet meer geldig (${s.status_label}). Er is niets uitgevoerd vanuit dit venster.`, 'error');
    } catch { /* keep the window; approve re-checks everything */ }
  }, 2000);

  load();
})();
