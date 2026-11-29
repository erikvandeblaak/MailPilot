// MailPilot Desktop, phase 1: read-only app.
// Rules (GUI_DESIGN § 5): every text from mail or the database is set with textContent; this
// file never assigns HTML, never builds frames and never decides about trust: Rust does.
'use strict';

(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);

  const state = {
    status: null,
    accounts: [],
    account: null,          // selected account id, or null = all accounts
    folders: {},            // account id -> folders
    folder: null,           // selected folder id, or null = inbox
    text: '',               // search text
    messages: [],
    cursor: null,
    selected: -1,
    openId: null,
    pending: [],
    loading: false,
  };

  // ---------- helpers ----------
  function el(tag, opts = {}, ...children) {
    const e = document.createElement(tag);
    if (opts.cls) e.className = opts.cls;
    if (opts.text !== undefined && opts.text !== null) e.textContent = String(opts.text);
    if (opts.title) e.title = opts.title;
    if (opts.attrs) for (const [k, v] of Object.entries(opts.attrs)) e.setAttribute(k, v);
    for (const c of children) if (c) e.appendChild(c);
    return e;
  }
  function clear(node) { while (node.firstChild) node.removeChild(node.firstChild); }
  function status(msg, isError = false) {
    const s = $('status');
    s.textContent = msg || '';
    s.classList.toggle('error', !!isError);
  }
  async function call(cmd, args) {
    try { return await invoke(cmd, args || {}); }
    catch (e) { status(String(e), true); throw e; }
  }
  const dateFmt = new Intl.DateTimeFormat('nl-NL', { day: 'numeric', month: 'short' });
  const timeFmt = new Intl.DateTimeFormat('nl-NL', { hour: '2-digit', minute: '2-digit' });
  const fullFmt = new Intl.DateTimeFormat('nl-NL', { dateStyle: 'full', timeStyle: 'short' });
  function shortDate(iso) {
    if (!iso) return '';
    const d = new Date(iso);
    if (isNaN(d)) return '';
    const today = new Date();
    return d.toDateString() === today.toDateString() ? timeFmt.format(d) : dateFmt.format(d);
  }
  function fullDate(iso) {
    const d = new Date(iso);
    return isNaN(d) ? '' : fullFmt.format(d);
  }
  function addr(a) {
    if (!a) return '';
    return a.name ? `${a.name} <${a.email}>` : a.email;
  }
  function size(n) {
    if (n === null || n === undefined) return '';
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${Math.round(n / 1024)} kB`;
    return `${(n / 1024 / 1024).toFixed(1)} MB`;
  }

  // ---------- status / header ----------
  async function loadStatus() {
    const s = await call('app_status');
    state.status = s;
    $('chip-mode').textContent = s.security_mode ? s.security_mode : '';
    $('chip-privacy').textContent = s.privacy_profile ? `AI: ${s.privacy_profile}` : '';
    const b = $('banner');
    const msg = s.open_error || (!s.trusted ? s.reason : null);
    b.textContent = msg || '';
    b.hidden = !msg;
  }

  // ---------- accounts & folders ----------
  async function loadAccounts() {
    try { state.accounts = await call('accounts'); } catch { state.accounts = []; }
    renderAccounts();
  }
  function navItem(label, selected, onClick, extra) {
    const li = el('li', { attrs: { role: 'option', 'aria-selected': selected ? 'true' : 'false', tabindex: '0' } },
      el('span', { cls: 'grow', text: label }), extra || null);
    li.addEventListener('click', onClick);
    li.addEventListener('keydown', (e) => { if (e.key === 'Enter') onClick(); });
    return li;
  }
  function renderAccounts() {
    const ul = $('accounts');
    clear(ul);
    if (state.accounts.length === 0) {
      ul.appendChild(el('li', { cls: 'muted small', text: state.status && state.status.open_error
        ? 'Niet beschikbaar.'
        : 'Nog geen accounts. Voer in een terminal "mailpilot setup" uit.' }));
      return;
    }
    if (state.accounts.length > 1) {
      ul.appendChild(navItem('Alle accounts', state.account === null && !state.folder, () => selectAccount(null)));
    }
    for (const a of state.accounts) {
      const id = String(a.id);
      ul.appendChild(navItem(a.display_name || id, state.account === id && !state.folder,
        () => selectAccount(id), el('span', { cls: 'count', text: a.email })));
      if (state.account === id) {
        for (const f of state.folders[id] || []) {
          const li = navItem(f.name, state.folder === f.id, () => selectFolder(f),
            f.unread ? el('span', { cls: 'count', text: String(f.unread) }) : null);
          li.classList.add('folder');
          ul.appendChild(li);
        }
      }
    }
  }
  async function selectAccount(id) {
    state.account = id;
    state.folder = null;
    renderAccounts();
    if (id && !state.folders[id]) {
      try { state.folders[id] = await call('folders', { account: id }); } catch { state.folders[id] = []; }
      renderAccounts();
    }
    await loadMessages(true);
  }
  async function selectFolder(f) {
    state.folder = f.id;
    renderAccounts();
    await loadMessages(true);
  }

  // ---------- message list ----------
  function listTitle() {
    if (state.text) return `Zoekresultaten voor “${state.text}”`;
    if (state.folder && state.account) {
      const f = (state.folders[state.account] || []).find((x) => x.id === state.folder);
      if (f) return f.name;
    }
    if (state.account) {
      const a = state.accounts.find((x) => String(x.id) === state.account);
      return `Inbox · ${a ? (a.display_name || a.id) : state.account}`;
    }
    return 'Inbox · alle accounts';
  }
  async function loadMessages(reset) {
    if (state.loading || state.accounts.length === 0) return;
    state.loading = true;
    $('list-title').textContent = listTitle();
    $('list-status').textContent = 'Laden…';
    if (reset) { state.messages = []; state.cursor = null; state.selected = -1; }
    try {
      const r = await call('list_messages', {
        account: state.account, folder: state.folder, text: state.text || null,
        unreadOnly: false, cursor: reset ? null : state.cursor,
      });
      state.messages = reset ? r.messages : state.messages.concat(r.messages);
      const c = (r.next_cursors || []).find(([acc]) => acc === state.account);
      state.cursor = state.account && c ? c[1] : null;
      const errs = (r.errors || []).map(([acc, msg]) => `${acc}: ${msg}`);
      $('list-status').textContent = errs.length ? errs.join(' · ') : `${state.messages.length} berichten`;
      status('');
    } catch {
      $('list-status').textContent = '';
    } finally {
      state.loading = false;
      renderMessages();
    }
  }
  function renderMessages() {
    const ul = $('messages');
    clear(ul);
    if (state.messages.length === 0 && !state.loading) {
      ul.appendChild(el('li', { cls: 'muted small', text: state.text ? 'Niets gevonden.' : 'Geen berichten.' }));
    }
    state.messages.forEach((m, i) => {
      const from = m.from ? (m.from.name || m.from.email) : '(onbekende afzender)';
      const li = el('li', { cls: m.unread ? 'unread' : '', attrs: { role: 'option', 'aria-selected': i === state.selected ? 'true' : 'false' } },
        el('div', { cls: 'row1' },
          el('span', { cls: 'from', text: from }),
          m.has_attachments ? el('span', { text: '📎', title: 'Heeft bijlagen' }) : null,
          el('span', { cls: 'date', text: shortDate(m.date) })),
        el('div', { cls: 'subject', text: m.subject || '(geen onderwerp)' }),
        m.snippet ? el('div', { cls: 'snippet', text: m.snippet }) : null);
      li.addEventListener('click', () => { state.selected = i; renderSelection(); openMessage(m.id); });
      ul.appendChild(li);
    });
    $('btn-more').hidden = !state.cursor;
  }
  function renderSelection() {
    [...$('messages').children].forEach((li, i) => li.setAttribute('aria-selected', i === state.selected ? 'true' : 'false'));
    const cur = $('messages').children[state.selected];
    if (cur) cur.scrollIntoView({ block: 'nearest' });
  }

  // ---------- reader ----------
  function showReader(node) {
    $('reader-empty').hidden = true;
    const r = $('reader');
    clear(r);
    r.appendChild(node);
    r.hidden = false;
    r.parentElement.scrollTop = 0;
  }
  async function openMessage(id) {
    state.openId = id;
    status('Bericht laden…');
    let m;
    try { m = await call('read_message', { id }); } catch { return; }
    if (state.openId !== id) return;
    status('');
    const frag = document.createDocumentFragment();
    frag.appendChild(el('h1', { text: m.subject || '(geen onderwerp)' }));
    for (const s of m.security_signals || []) {
      const sev = String(s.severity || '').toLowerCase();
      frag.appendChild(el('div', { cls: 'signal' + (sev === 'high' ? ' high' : ''), attrs: { role: 'note' },
        text: (sev === 'high' ? '⚠ Let op: ' : '⚠ ') + s.message }));
    }
    const dl = el('dl', { cls: 'headers' });
    const row = (k, v) => { if (v) { dl.appendChild(el('dt', { text: k })); dl.appendChild(el('dd', { text: v })); } };
    row('Van', addr(m.from));
    row('Aan', (m.to || []).map(addr).join(', '));
    row('CC', (m.cc || []).map(addr).join(', '));
    row('Antwoord naar', (m.reply_to || []).map(addr).join(', '));
    row('Datum', m.date ? fullDate(m.date) : '');
    row('Account', m.account);
    frag.appendChild(dl);
    if (m.trust && m.trust.note) frag.appendChild(el('p', { cls: 'trust', text: m.trust.note }));
    if (m.body_withheld) {
      frag.appendChild(el('p', { cls: 'withheld', text: m.body_withheld }));
    } else {
      frag.appendChild(el('pre', { cls: 'body', text: m.body || '(geen tekst)' }));
      if (m.body_truncated) frag.appendChild(el('p', { cls: 'muted small', text: 'De tekst is ingekort.' }));
    }
    const atts = (m.attachments || []).filter((a) => !a.inline);
    if (atts.length) {
      frag.appendChild(el('h2', { text: 'Bijlagen' }));
      const ul = el('ul', { cls: 'attachments' });
      for (const a of atts) ul.appendChild(el('li', { text: `${a.filename || '(naamloos)'} · ${a.mime_type} · ${size(a.size)}` }));
      frag.appendChild(ul);
      frag.appendChild(el('p', { cls: 'muted small', text: 'Bijlagen worden in MailPilot niet geopend.' }));
    }
    showReader(frag);
    // Read state comes from the server on the next sync; update the row locally.
    const row2 = state.messages.find((x) => x.id === id);
    if (row2 && row2.unread) { row2.unread = false; renderMessages(); renderSelection(); }
  }

  // ---------- approval queue ----------
  async function loadPending() {
    try { state.pending = await call('pending'); } catch { state.pending = []; }
    const ul = $('pending');
    clear(ul);
    $('pending-count').textContent = state.pending.length ? `(${state.pending.length})` : '';
    $('pending-empty').hidden = state.pending.length > 0;
    for (const p of state.pending) {
      const badge = el('span', { cls: 'badge ' + (p.by === 'claude' ? 'claude' : 'you'), text: p.by === 'claude' ? 'Claude' : 'u' });
      ul.appendChild(navItem(p.kind_label, false, () => openAction(p.action_id), badge));
    }
  }
  function openAction(id) {
    const p = state.pending.find((x) => x.action_id === id);
    if (!p) { status('Dit voorstel staat niet (meer) in de wachtrij.', true); return; }
    const frag = document.createDocumentFragment();
    frag.appendChild(el('h1', { text: p.kind_label }));
    frag.appendChild(el('p', {},
      el('span', { cls: 'badge ' + (p.by === 'claude' ? 'claude' : 'you'), text: p.by === 'claude' ? 'Claude' : 'u' }),
      el('span', { text: p.by === 'claude' ? '  Voorgesteld door Claude (MCP)' : '  Door u voorgesteld' })));
    const dl = el('dl', { cls: 'headers' });
    const row = (k, v) => { dl.appendChild(el('dt', { text: k })); dl.appendChild(el('dd', { text: v })); };
    row('Status', p.status_label);
    row('Account', p.account);
    row('Aangemaakt', fullDate(p.created_at));
    row('Verloopt', fullDate(p.expires_at));
    row('Controlecode', p.check_code);
    frag.appendChild(dl);
    frag.appendChild(el('pre', { cls: 'preview', text: p.preview }));
    const trusted = state.status && state.status.trusted;
    const btn = el('button', { cls: 'btn primary', text: 'Goedkeuren in terminal', attrs: { type: 'button' } });
    if (!trusted) btn.disabled = true;
    btn.addEventListener('click', async () => {
      try { await call('open_in_terminal'); status('Terminal geopend: keur daar goed met de code van 4 letters.'); } catch { /* shown */ }
    });
    frag.appendChild(el('div', { cls: 'actions' }, btn,
      el('span', { cls: 'muted small', text: trusted
        ? 'Er wordt niets verzonden of gewijzigd zonder uw goedkeuring met code in de terminal.'
        : 'Beperkte modus: goedkeuren kan alleen in een eigen terminal.' })));
    showReader(frag);
  }

  // ---------- Claude activity ----------
  async function loadActivity() {
    let items = [];
    try { items = await call('claude_activity'); } catch { /* shown */ }
    const ul = $('activity');
    clear(ul);
    if (items.length === 0) {
      ul.appendChild(el('li', { cls: 'muted', text: 'Nog geen activiteit van Claude.' }));
      return;
    }
    for (const it of items.slice(0, 50)) {
      const d = new Date(it.at);
      const li = el('li', {},
        el('span', { cls: 'time', text: isNaN(d) ? '' : `${dateFmt.format(d)} ${timeFmt.format(d)}` }),
        el('span', { cls: it.outcome === 'denied' ? 'denied' : '', text: it.text + (it.account ? ` (${it.account})` : '') }));
      if (it.action_id && state.pending.some((p) => p.action_id === it.action_id)) {
        const a = el('a', { text: 'Bekijken', attrs: { tabindex: '0', role: 'button' } });
        a.addEventListener('click', () => openAction(it.action_id));
        a.addEventListener('keydown', (e) => { if (e.key === 'Enter') openAction(it.action_id); });
        li.appendChild(a);
      }
      ul.appendChild(li);
    }
  }

  // ---------- sync ----------
  async function sync() {
    const b = $('btn-sync');
    if (b.disabled) return;
    b.disabled = true;
    status('Synchroniseren…');
    try {
      const reports = await call('sync', { account: state.account });
      const failed = reports.filter((r) => r.error);
      status(failed.length ? failed.map((r) => `${r.account}: ${r.error}`).join(' · ') : 'Bijgewerkt.', failed.length > 0);
      await loadMessages(true);
    } catch { /* shown */ } finally { b.disabled = false; }
  }

  // ---------- keyboard & events ----------
  let scale = 1;
  function setScale(s) {
    scale = Math.min(1.6, Math.max(0.8, s));
    document.documentElement.style.setProperty('--scale', String(scale));
  }
  function inField(e) { return e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement; }
  document.addEventListener('keydown', (e) => {
    if (e.ctrlKey && (e.key === '+' || e.key === '=')) { e.preventDefault(); setScale(scale + 0.1); return; }
    if (e.ctrlKey && e.key === '-') { e.preventDefault(); setScale(scale - 0.1); return; }
    if (e.ctrlKey && e.key === '0') { e.preventDefault(); setScale(1); return; }
    // Block reload and print: the app has no reason for them.
    if ((e.ctrlKey && (e.key === 'r' || e.key === 'p')) || e.key === 'F5') { e.preventDefault(); return; }
    if (e.key === 'Escape') {
      if (!$('help').hidden) { $('help').hidden = true; return; }
      if (inField(e) && state.text) { $('search').value = ''; state.text = ''; loadMessages(true); }
      if (inField(e)) e.target.blur();
      return;
    }
    if (inField(e) || e.ctrlKey || e.altKey || e.metaKey) return;
    if (e.key === '/') { e.preventDefault(); $('search').focus(); }
    else if (e.key === '?') { $('help').hidden = false; $('help-close').focus(); }
    else if (e.key === 's' || e.key === 'S') { sync(); }
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      if (state.messages.length === 0) return;
      e.preventDefault();
      const d = e.key === 'ArrowDown' ? 1 : -1;
      state.selected = Math.max(0, Math.min(state.messages.length - 1, state.selected + d));
      renderSelection();
    } else if (e.key === 'Enter') {
      // Enter on a focused button or list item activates that element instead.
      const a = document.activeElement;
      if (a && a !== document.body && a !== $('messages')) return;
      const m = state.messages[state.selected];
      if (m) { e.preventDefault(); openMessage(m.id); }
    }
  });
  document.addEventListener('contextmenu', (e) => e.preventDefault());
  $('search-form').addEventListener('submit', (e) => {
    e.preventDefault();
    state.text = $('search').value.trim();
    loadMessages(true);
  });
  $('btn-sync').addEventListener('click', sync);
  $('btn-more').addEventListener('click', () => loadMessages(false));
  $('btn-help').addEventListener('click', () => { $('help').hidden = false; $('help-close').focus(); });
  $('help-close').addEventListener('click', () => { $('help').hidden = true; });
  $('activity-toggle').addEventListener('click', () => {
    const t = $('activity-toggle');
    const open = t.getAttribute('aria-expanded') !== 'true';
    t.setAttribute('aria-expanded', open ? 'true' : 'false');
    $('activity').hidden = !open;
  });

  // ---------- start ----------
  (async () => {
    try { await loadStatus(); } catch { return; }
    await loadAccounts();
    await loadPending();
    await loadActivity();
    if (state.accounts.length === 1) await selectAccount(String(state.accounts[0].id));
    else await loadMessages(true);
    // Live: the database changed (e.g. a new proposal from Claude). Refresh queue and
    // activity only; the message list is refreshed on request, so refreshing never writes.
    await listen('db-changed', async () => {
      await loadStatus().catch(() => {});
      await loadPending();
      await loadActivity();
    });
  })();
})();
