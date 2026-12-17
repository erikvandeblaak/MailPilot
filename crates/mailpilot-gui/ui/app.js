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
    drafts: [],
    current: null,          // the opened message (MessageView)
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

  // Provenance from Rust: "you" (a human here or in the dashboard), "claude" (MCP) or "agent"
  // (a script or agent shell through the command line, or an app started from an agent).
  function badge(by) {
    const label = by === 'you' ? 'u' : (by === 'claude' ? 'Claude' : 'Agent');
    return el('span', { cls: 'badge ' + (by === 'you' ? 'you' : 'claude'), text: label });
  }
  function byText(by) {
    if (by === 'you') return '  Door u voorgesteld';
    if (by === 'claude') return '  Voorgesteld door Claude (MCP)';
    return '  Voorgesteld door een script of AI-agent (opdrachtregel)';
  }
  function limited() { return !(state.status && state.status.trusted); }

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
    $('btn-new').disabled = !s.trusted;
    $('btn-add-account').hidden = !s.trusted;
  }

  // ---------- accounts & folders ----------
  async function loadAccounts() {
    const before = new Map(state.accounts.map((a) => [String(a.id), a.mailbox_rev]));
    try { state.accounts = await call('accounts'); } catch { state.accounts = []; }
    const now = new Map(state.accounts.map((a) => [String(a.id), a.mailbox_rev]));
    // An account removed, or pointed at another mailbox (address or server), elsewhere: its
    // folders and the messages shown from it are fetched again.
    const stale = [...before.keys()].filter((id) => now.get(id) !== before.get(id));
    if (stale.length === 0) { renderAccounts(); return; }
    for (const id of stale) delete state.folders[id];
    if (state.account && !now.has(state.account)) {
      state.account = null;
      state.folder = null;
    } else if (state.account && stale.includes(state.account)) {
      state.folder = null;
      try { state.folders[state.account] = await call('folders', { account: state.account }); }
      catch { state.folders[state.account] = []; }
    }
    renderAccounts();
    // A message of that account may be open: close it, so no shortcut acts on it.
    if (state.current && stale.includes(String(state.current.account))) closeReader();
    if (state.accounts.length === 0) {
      // The last account is gone: nothing of it stays on screen.
      closeReader();
      state.messages = [];
      state.cursor = null;
      state.selected = -1;
      renderMessages();
      $('list-title').textContent = listTitle();
      $('list-status').textContent = '';
    } else {
      await loadMessages(true);
    }
  }
  async function editAccount(id) {
    try { await call('open_account_window', { account: id }); } catch { /* shown */ }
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
        : 'Nog geen accounts. Klik op "Account toevoegen" hieronder.' }));
      return;
    }
    if (state.accounts.length > 1) {
      ul.appendChild(navItem('Alle accounts', state.account === null && !state.folder, () => selectAccount(null)));
    }
    for (const a of state.accounts) {
      const id = String(a.id);
      const extra = [el('span', { cls: 'count', text: a.email })];
      if (!limited()) {
        const gear = el('button', { cls: 'btn gear', text: '⚙', attrs: {
          type: 'button', title: 'Account bewerken of verwijderen',
          'aria-label': `Instellingen van ${a.display_name || id}` } });
        gear.addEventListener('click', (e) => { e.stopPropagation(); editAccount(id); });
        gear.addEventListener('keydown', (e) => e.stopPropagation());
        extra.push(gear);
      }
      ul.appendChild(navItem(a.display_name || id, state.account === id && !state.folder,
        () => selectAccount(id), el('span', { cls: 'acct-extra' }, ...extra)));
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
  // New mail appears by itself: the first page of the list is fetched again quietly every
  // two minutes while the window is visible, and when the user comes back to the window.
  // The selection is kept; pages loaded with "Meer laden" are left alone. Fetching the list
  // updates the metadata cache, but `db-changed` never reloads the list, so no loop.
  let lastListLoad = Date.now();
  async function refreshQuietly() {
    if (state.loading || state.accounts.length === 0 || state.messages.length > 50) return;
    const keep = state.messages[state.selected] ? state.messages[state.selected].id : null;
    state.loading = true;
    try {
      const r = await invoke('list_messages', {
        account: state.account, folder: state.folder, text: state.text || null,
        unreadOnly: false, cursor: null,
      });
      const before = new Set(state.messages.map((m) => m.id));
      const fresh = r.messages.filter((m) => !before.has(m.id)).length;
      state.messages = r.messages;
      const c = (r.next_cursors || []).find(([acc]) => acc === state.account);
      state.cursor = state.account && c ? c[1] : null;
      state.selected = keep ? state.messages.findIndex((m) => m.id === keep) : -1;
      $('list-status').textContent = (fresh ? `${fresh} nieuw · ` : '')
        + `${state.messages.length} berichten · bijgewerkt ${timeFmt.format(new Date())}`;
    } catch { /* a quiet refresh never interrupts the user; the next one tries again */ }
    finally {
      state.loading = false;
      lastListLoad = Date.now();
      renderMessages();
      renderSelection();
    }
  }
  setInterval(() => {
    if (!document.hidden && Date.now() - lastListLoad > 120000) refreshQuietly();
  }, 30000);
  window.addEventListener('focus', () => {
    if (Date.now() - lastListLoad > 10000) refreshQuietly();
  });

  async function loadMessages(reset) {
    if (state.loading || state.accounts.length === 0) return;
    lastListLoad = Date.now();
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
    state.current = m;
    status('');
    const frag = document.createDocumentFragment();
    const bar = el('div', { cls: 'toolbar', attrs: { role: 'toolbar', 'aria-label': 'Acties' } });
    const act = (label, title, fn, cls) => {
      const b = el('button', { cls: 'btn' + (cls ? ' ' + cls : ''), text: label, title, attrs: { type: 'button' } });
      if (limited()) { b.disabled = true; b.title = 'Niet beschikbaar in beperkte modus'; }
      b.addEventListener('click', fn);
      bar.appendChild(b);
    };
    act('↩ Antwoorden', 'Antwoorden (R)', () => replyTo(false));
    act('↩↩ Allen antwoorden', 'Allen antwoorden', () => replyTo(true));
    act('→ Doorsturen', 'Doorsturen (F)', forwardCurrent);
    act('🗄 Archiveren', 'Archiveren voorstellen (A)', () => proposeMailbox('archive'));
    act('🗑 Prullenbak', 'Naar prullenbak voorstellen (D)', () => proposeMailbox('trash'), 'danger');
    act('Markeer ongelezen', 'Als ongelezen markeren voorstellen', () => proposeMailbox('mark_unread'));
    frag.appendChild(bar);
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
    if (m.links && m.links.length) frag.appendChild(renderLinks(id, m.links));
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

  // ---------- links (GUI_DESIGN D4) ----------
  // Rust lists the links of the open message; the page shows the real domain, asks for
  // confirmation and then only says "open number N of this message". Nothing in the mail text
  // itself is clickable.
  function linkWarnings(l) {
    const w = [];
    if (l.userinfo) w.push(`Misleidend adres: de tekst vóór "@" hoort er niet bij. De link gaat echt naar ${l.domain}.`);
    if (l.idn) w.push('Internationale domeinnaam: kan lijken op een bekende naam, maar een andere zijn.');
    if (l.ip) w.push('Een IP-adres in plaats van een naam: ongebruikelijk voor betrouwbare websites.');
    if (l.insecure) w.push('Niet versleuteld (http): wat u daar invult, kan worden meegelezen.');
    return w;
  }
  function renderLinks(id, links) {
    const wrap = document.createDocumentFragment();
    wrap.appendChild(el('h2', { text: `Links in dit bericht (${links.length})` }));
    const ul = el('ul', { cls: 'links' });
    links.forEach((l, index) => {
      const what = el('div', { cls: 'what' },
        el('span', { cls: 'domain', text: l.domain }),
        ...linkWarnings(l).map((t) => el('div', { cls: 'warn', text: '⚠ ' + t })),
        el('span', { cls: 'url', text: l.url }));
      const open = el('button', { cls: 'btn', text: 'Openen…', title: 'Openen in uw browser (na bevestiging)', attrs: { type: 'button' } });
      if (limited()) { open.disabled = true; open.title = 'Niet beschikbaar in beperkte modus'; }
      open.addEventListener('click', () => confirmLink(id, index, l));
      const copy = el('button', { cls: 'btn', text: 'Kopiëren', title: 'Adres kopiëren', attrs: { type: 'button' } });
      copy.addEventListener('click', async () => {
        try { await navigator.clipboard.writeText(l.url); status('Adres gekopieerd.'); }
        catch { status('Kopiëren lukte niet. Selecteer het adres en druk op Ctrl+C (Mac: Cmd+C).', true); }
      });
      ul.appendChild(el('li', {}, what, open, copy));
    });
    wrap.appendChild(ul);
    wrap.appendChild(el('p', { cls: 'muted small', text: 'Links in de tekst zelf zijn niet aanklikbaar. Openen gaat alleen via deze lijst, na uw bevestiging.' }));
    return wrap;
  }
  let pendingLink = null;
  let linkReturnFocus = null;
  let linkArmTimer = null;
  // Everything behind the confirmation is inert: no focus, no clicks, no Enter (review finding 3).
  function setBackgroundInert(on) {
    for (const node of document.body.children) {
      if (node.id !== 'link-confirm' && node.tagName !== 'SCRIPT') node.inert = on;
    }
  }
  function confirmLink(id, index, l) {
    pendingLink = { id, index, url: l.url, domain: l.domain };
    linkReturnFocus = document.activeElement;
    $('link-domain').textContent = l.domain;
    $('link-url').textContent = l.url;
    const w = $('link-warnings');
    clear(w);
    for (const t of linkWarnings(l)) w.appendChild(el('div', { cls: 'signal high', attrs: { role: 'note' }, text: '⚠ ' + t }));
    // A double click on "Openen…" must not land on "Openen in browser": armed after a moment.
    $('link-open').disabled = true;
    clearTimeout(linkArmTimer);
    linkArmTimer = setTimeout(() => { $('link-open').disabled = false; }, 400);
    setBackgroundInert(true);
    $('link-confirm').hidden = false;
    $('link-cancel').focus();
  }
  function closeLinkConfirm() {
    pendingLink = null;
    clearTimeout(linkArmTimer);
    $('link-confirm').hidden = true;
    setBackgroundInert(false);
    if (linkReturnFocus && linkReturnFocus.isConnected) linkReturnFocus.focus();
    linkReturnFocus = null;
  }
  $('link-cancel').addEventListener('click', closeLinkConfirm);
  $('link-open').addEventListener('click', async () => {
    const p = pendingLink;
    closeLinkConfirm();
    if (!p) return;
    try {
      await call('open_link', { id: p.id, index: p.index, url: p.url });
      status(`Geopend in uw browser: ${p.domain}`);
    } catch { /* status() shows the reason */ }
  });

  // ---------- drafts & compose (phase 2a) ----------
  async function loadDrafts() {
    try { state.drafts = await call('drafts'); } catch { state.drafts = []; }
    const ul = $('drafts');
    clear(ul);
    $('drafts-count').textContent = state.drafts.length ? `(${state.drafts.length})` : '';
    for (const d of state.drafts.slice(0, 30)) {
      ul.appendChild(navItem(d.subject || '(geen onderwerp)', false, () => compose(d),
        el('span', { cls: 'count', text: shortDate(d.updated_at) })));
    }
  }
  function field(label, input) {
    return el('label', {}, el('span', { text: label }), input);
  }
  // Compose view for a new message (d = null) or an existing local draft.
  function compose(d) {
    state.openId = null;
    state.current = null;
    const form = el('form', { cls: 'compose', attrs: { 'aria-label': 'Bericht schrijven' } });
    const account = el('select', { attrs: { 'aria-label': 'Account' } });
    for (const a of state.accounts) {
      const o = el('option', { text: `${a.display_name || a.id} <${a.email}>` });
      o.value = String(a.id);
      account.appendChild(o);
    }
    if (d) { account.value = d.account; account.disabled = true; }
    else if (state.account) account.value = state.account;
    const to = el('input', { attrs: { type: 'text', autocomplete: 'off', placeholder: 'naam@voorbeeld.nl, …' } });
    const cc = el('input', { attrs: { type: 'text', autocomplete: 'off' } });
    const bcc = el('input', { attrs: { type: 'text', autocomplete: 'off', placeholder: 'verborgen ontvangers (meestal leeg)' } });
    const subject = el('input', { attrs: { type: 'text', autocomplete: 'off', maxlength: '998' } });
    const body = el('textarea', { attrs: { spellcheck: 'true', lang: 'nl' } });
    if (d) {
      to.value = d.to.join(', ');
      cc.value = d.cc.join(', ');
      bcc.value = (d.bcc || []).join(', ');
      subject.value = d.subject;
      body.value = d.body;
    }
    const withheld = !!(d && d.body_withheld);
    if (withheld || limited()) {
      for (const f of [account, to, cc, bcc, subject, body]) f.disabled = true;
    }
    let draftId = d ? d.id : null;
    form.appendChild(el('h1', { text: d ? 'Concept bewerken' : 'Nieuw bericht' }));
    if (!d) form.appendChild(field('Van', account));
    else form.appendChild(el('p', { cls: 'muted small', text: `Account: ${d.account}` }));
    form.appendChild(field('Aan', to));
    form.appendChild(field('CC', cc));
    form.appendChild(field('BCC', bcc));
    if (d && d.bcc && d.bcc.length) {
      form.appendChild(el('p', { cls: 'signal', attrs: { role: 'note' },
        text: '⚠ Let op: dit concept heeft verborgen ontvangers (BCC). Controleer ze voordat u het verzenden voorstelt.' }));
    }
    if (withheld) {
      form.appendChild(el('p', { cls: 'withheld', text: 'De tekst van dit concept wordt hier niet getoond (privacyprofiel). Bewerken kan alleen in een vertrouwd venster.' }));
    } else if (limited()) {
      form.appendChild(el('p', { cls: 'withheld', text: 'Beperkte modus: schrijven en voorstellen is uitgeschakeld.' }));
    }
    form.appendChild(field('Onderwerp', subject));
    form.appendChild(body);
    async function save() {
      const saved = await call('draft_save', { form: {
        id: draftId, account: account.value, to: to.value, cc: cc.value, bcc: bcc.value,
        subject: subject.value, body: body.value,
      } });
      draftId = saved.id;
      await loadDrafts();
      return saved;
    }
    const bar = el('div', { cls: 'actions' });
    const bSave = el('button', { cls: 'btn', text: 'Opslaan als concept', attrs: { type: 'button' } });
    bSave.addEventListener('click', async () => { try { await save(); status('Concept opgeslagen (alleen op deze computer).'); } catch { /* shown */ } });
    const bSend = el('button', { cls: 'btn primary', text: 'Verzenden voorstellen…', attrs: { type: 'submit' } });
    const bDel = el('button', { cls: 'btn danger', text: 'Concept verwijderen', attrs: { type: 'button' } });
    bDel.addEventListener('click', async () => {
      if (!draftId) { closeReader(); return; }
      try { await call('draft_delete', { id: draftId }); await loadDrafts(); closeReader(); status('Concept verwijderd.'); } catch { /* shown */ }
    });
    const bClose = el('button', { cls: 'btn', text: 'Sluiten', attrs: { type: 'button' } });
    bClose.addEventListener('click', closeReader);
    if (withheld || limited()) { bSend.disabled = true; bSave.disabled = true; bDel.disabled = true; }
    bar.append(bSend, bSave, bDel, bClose);
    form.appendChild(bar);
    form.appendChild(el('p', { cls: 'muted small', text:
      'Verzenden voorstellen verstuurt nog niets: het bericht komt in de wachtrij en wordt pas verzonden nadat u het hebt goedgekeurd met de code.' }));
    form.addEventListener('submit', async (e) => {
      e.preventDefault();
      try {
        const saved = await save();
        const v = await call('propose_send', { draftId: saved.id });
        await loadPending();
        openAction(v.action_id, 'Het voorstel staat in de wachtrij. Klik op Bekijken en goedkeuren… om het met de code te verzenden.');
      } catch { /* shown */ }
    });
    showReader(form);
    (d ? body : to).focus();
  }
  function closeReader() {
    state.openId = null;
    state.current = null;
    clear($('reader'));
    $('reader').hidden = true;
    $('reader-empty').hidden = false;
  }
  async function replyTo(all) {
    if (!state.current || limited()) return;
    try { compose(await call('draft_reply', { messageId: state.current.id, replyAll: all })); await loadDrafts(); } catch { /* shown */ }
  }
  async function forwardCurrent() {
    if (!state.current || limited()) return;
    try { compose(await call('draft_forward', { messageId: state.current.id })); await loadDrafts(); } catch { /* shown */ }
  }
  async function proposeMailbox(kind) {
    if (!state.current || limited()) return;
    try {
      const v = await call('propose_mailbox', { kind, messageIds: [state.current.id] });
      await loadPending();
      openAction(v.action_id, 'Voorstel gemaakt. Er verandert pas iets nadat u het hebt goedgekeurd met de code.');
    } catch { /* shown */ }
  }

  // ---------- approval queue ----------
  async function loadPending() {
    try { state.pending = await call('pending'); } catch { state.pending = []; }
    const ul = $('pending');
    clear(ul);
    $('pending-count').textContent = state.pending.length ? `(${state.pending.length})` : '';
    $('pending-empty').hidden = state.pending.length > 0;
    for (const p of state.pending) {
      ul.appendChild(navItem(p.kind_label, false, () => openAction(p.action_id), badge(p.by)));
    }
  }
  function openAction(id, notice) {
    const p = state.pending.find((x) => x.action_id === id);
    if (!p) { status('Dit voorstel staat niet (meer) in de wachtrij.', true); return; }
    state.openId = null;
    state.current = null;
    const frag = document.createDocumentFragment();
    if (notice) frag.appendChild(el('p', { cls: 'notice', attrs: { role: 'status' }, text: notice }));
    frag.appendChild(el('h1', { text: p.kind_label }));
    frag.appendChild(el('p', {}, badge(p.by), el('span', { text: byText(p.by) })));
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
    // Approve in the app: Rust opens the separate approval window (only after this click).
    const bApprove = el('button', { cls: 'btn primary', text: 'Bekijken en goedkeuren…', attrs: { type: 'button' } });
    if (!trusted) bApprove.disabled = true;
    bApprove.addEventListener('click', async () => {
      try { await call('review_proposal', { actionId: p.action_id }); status('Goedkeuringsvenster geopend.'); } catch { /* shown */ }
    });
    const btn = el('button', { cls: 'btn', text: 'Goedkeuren in terminal', attrs: { type: 'button' } });
    if (!trusted) btn.disabled = true;
    btn.addEventListener('click', async () => {
      try { await call('open_in_terminal'); status('Terminal geopend: keur daar goed met de code van 4 letters.'); } catch { /* shown */ }
    });
    const bCancel = el('button', { cls: 'btn danger', text: 'Voorstel intrekken', attrs: { type: 'button' } });
    if (!trusted) bCancel.disabled = true;
    bCancel.addEventListener('click', async () => {
      try { await call('cancel_action', { actionId: p.action_id }); await loadPending(); closeReader(); status('Voorstel ingetrokken; er wordt niets uitgevoerd.'); } catch { /* shown */ }
    });
    frag.appendChild(el('div', { cls: 'actions' }, bApprove, btn, bCancel,
      el('span', { cls: 'muted small', text: trusted
        ? 'Er wordt niets verzonden of gewijzigd zonder uw goedkeuring met de code van 4 letters.'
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
  function inField(e) {
    return e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement
      || e.target instanceof HTMLSelectElement;
  }
  document.addEventListener('keydown', (e) => {
    const mod = e.ctrlKey || e.metaKey; // Cmd on a Mac
    if (mod && (e.key === '+' || e.key === '=')) { e.preventDefault(); setScale(scale + 0.1); return; }
    if (mod && e.key === '-') { e.preventDefault(); setScale(scale - 0.1); return; }
    if (mod && e.key === '0') { e.preventDefault(); setScale(1); return; }
    // Block reload and print: the app has no reason for them.
    if ((mod && (e.key === 'r' || e.key === 'p')) || e.key === 'F5') { e.preventDefault(); return; }
    // While the link confirmation is open, no shortcut may act behind it.
    if (!$('link-confirm').hidden) {
      if (e.key === 'Escape') { e.preventDefault(); closeLinkConfirm(); }
      return;
    }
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
    else if (e.key === 'n' || e.key === 'N') { if (state.accounts.length && !limited()) compose(null); }
    else if (e.key === 'r' || e.key === 'R') { replyTo(false); }
    else if (e.key === 'f' || e.key === 'F') { forwardCurrent(); }
    else if (e.key === 'a' || e.key === 'A') { proposeMailbox('archive'); }
    else if (e.key === 'd' || e.key === 'D') { proposeMailbox('trash'); }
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
  $('btn-new').addEventListener('click', () => {
    if (limited()) { status('Niet beschikbaar in beperkte modus.', true); return; }
    if (state.accounts.length) compose(null);
    else status('Voeg eerst een account toe: voer in een terminal "mailpilot setup" uit.', true);
  });
  $('btn-more').addEventListener('click', () => loadMessages(false));
  $('btn-add-account').addEventListener('click', async () => {
    try { await call('open_account_window'); } catch { /* shown */ }
  });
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
    await loadDrafts();
    await loadPending();
    await loadActivity();
    if (state.accounts.length === 1) await selectAccount(String(state.accounts[0].id));
    else await loadMessages(true);
    // Live: the database changed (e.g. a new proposal from Claude). Refresh queue and
    // activity only; the message list is refreshed on request, so refreshing never writes.
    await listen('db-changed', async () => {
      await loadStatus().catch(() => {});
      await loadAccounts();
      await loadDrafts();
      await loadPending();
      await loadActivity();
    });
  })();
})();
