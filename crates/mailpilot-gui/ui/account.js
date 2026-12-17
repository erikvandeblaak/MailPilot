// MailPilot account window: add an account, or edit or remove the account the main window
// opened it for (Rust decides which; this page never names another account). The form,
// including a password, goes straight to Rust, which stores the password in the OS keyring;
// the connection test is a separate step without the password. Text is shown with
// textContent only.
'use strict';
(() => {
  const { invoke } = window.__TAURI__.core;
  const $ = (id) => document.getElementById(id);
  // WebView2 ignores window.close() here; Rust closes the calling window.
  const closeSelf = () => invoke('close_self').catch(() => {});
  let busy = false;
  let mode = 'add';
  let details = null; // edit mode: the settings as loaded (never a password)

  function line(text, cls) {
    const p = document.createElement('p');
    p.textContent = text;
    if (cls) p.className = cls;
    $('result').appendChild(p);
    return p;
  }
  function clearResult() { while ($('result').firstChild) $('result').removeChild($('result').firstChild); }
  function button(text, cls, onClick) {
    const b = document.createElement('button');
    b.type = 'button';
    b.className = 'btn ' + (cls || '');
    b.textContent = text;
    b.addEventListener('click', onClick);
    return b;
  }

  // Sensible defaults: the username shown follows the e-mail address; ports set the security.
  $('email').addEventListener('input', () => {
    const user = ($('username').value || '').trim();
    if (!user) $('username').placeholder = $('email').value.trim() || 'leeg = e-mailadres';
  });
  $('imap-port').addEventListener('change', () => {
    $('imap-security').value = $('imap-port').value === '993' ? 'tls' : 'starttls';
  });
  $('smtp-port').addEventListener('change', () => {
    $('smtp-security').value = $('smtp-port').value === '465' ? 'tls' : 'starttls';
  });

  function formValues() {
    return {
      email: $('email').value.trim(),
      display_name: $('display-name').value.trim(),
      sender_name: $('sender-name').value.trim(),
      imap_host: $('imap-host').value.trim(),
      imap_port: Number($('imap-port').value) || 993,
      imap_security: $('imap-security').value,
      smtp_host: $('smtp-host').value.trim(),
      smtp_port: Number($('smtp-port').value) || 587,
      smtp_security: $('smtp-security').value,
      username: $('username').value.trim(),
      signature: $('signature').value,
    };
  }

  // ---------- connection test (add and edit) ----------
  async function showTest(header) {
    line('Verbinding testen… (inloggen zonder iets te verzenden)');
    let t;
    try { t = await invoke('account_test'); } catch (err) { clearResult(); line(String(err), 'error'); return null; }
    clearResult();
    if (header) line(header, 'ok');
    line(t.imap_ok ? '✓ Ontvangen (IMAP): verbinden en inloggen gelukt.' : `✗ Ontvangen (IMAP): ${t.imap_error}`, t.imap_ok ? 'ok' : 'error');
    line(t.smtp_ok ? '✓ Verzenden (SMTP): verbinden en inloggen gelukt (niets verzonden).' : `✗ Verzenden (SMTP): ${t.smtp_error}`, t.smtp_ok ? 'ok' : 'error');
    return t;
  }

  async function testNewAccount(id) {
    const t = await showTest(`Account '${id}' is opgeslagen.`);
    if (!t) return;
    if (t.imap_ok && t.smtp_ok) {
      line('Klaar. Uw mail verschijnt in het hoofdvenster; dit venster kunt u sluiten.');
      return;
    }
    line('Klopt er iets niet, zoals een tikfout in het wachtwoord of de server? Pas het aan en probeer opnieuw.');
    const actions = document.createElement('div');
    actions.className = 'actions';
    actions.append(
      button('Gegevens aanpassen en opnieuw proberen', 'primary', async () => {
        try {
          await invoke('account_undo');
          clearResult();
          line('Het account is weer verwijderd. Pas de gegevens aan en klik opnieuw op Toevoegen en testen.');
          $('form').hidden = false;
          $('password').focus();
        } catch (err) { line(String(err), 'error'); }
      }),
      button('Toch bewaren', '', () => closeSelf()),
    );
    $('result').appendChild(actions);
  }

  // ---------- add ----------
  async function submitAdd() {
    clearResult();
    line('Account opslaan…');
    const form = Object.assign(formValues(), { id: $('id').value.trim(), password: $('password').value });
    // The field is cleared at once; on a retry the user types the password again.
    $('password').value = '';
    try {
      const r = await invoke('account_add', { form });
      form.password = '';
      $('form').hidden = true;
      clearResult();
      await testNewAccount(r.id);
    } catch (err) {
      form.password = '';
      clearResult();
      line(String(err), 'error');
      $('password').focus();
    }
  }

  // ---------- edit ----------
  function fill(d) {
    const imap = d.imap || {};
    const smtp = d.smtp || {};
    $('id').value = d.id;
    $('id').readOnly = true;
    $('email').value = d.email;
    $('display-name').value = d.display_name;
    $('sender-name').value = d.sender_name;
    $('signature').value = d.signature;
    $('imap-host').value = imap.host || '';
    $('imap-port').value = imap.port || 993;
    $('imap-security').value = imap.security || 'tls';
    // Shown empty when it simply follows the IMAP server / e-mail address (the defaults).
    $('smtp-host').value = smtp.host && smtp.host !== imap.host ? smtp.host : '';
    $('smtp-port').value = smtp.port || 587;
    $('smtp-security').value = smtp.security || 'starttls';
    $('username').value = imap.username && imap.username !== d.email ? imap.username : '';
    $('username').placeholder = d.email || 'leeg = e-mailadres';
  }

  function setupEdit(d) {
    details = d;
    const gmail = d.provider === 'gmail';
    document.title = 'MailPilot – account bewerken';
    $('title').textContent = `Account bewerken: ${d.display_name || d.id}`;
    $('intro').textContent = gmail
      ? 'Gmail-account. Naam, weergavenaam en handtekening kunt u hier aanpassen; het adres hoort bij de Google-toestemming.'
      : 'Pas aan wat nodig is en klik op Opslaan. Laat het wachtwoordveld leeg om het huidige wachtwoord te houden.';
    fill(d);
    $('id-row').title = 'De account-id kan niet worden gewijzigd.';
    $('btn-add').textContent = 'Opslaan';
    $('btn-test').hidden = gmail;
    $('password').required = false;
    $('password').placeholder = d.has_password ? 'leeg = ongewijzigd' : 'nog geen wachtwoord opgeslagen';
    $('pw-label').textContent = 'Nieuw wachtwoord';
    if (gmail) {
      $('pw-row').hidden = true;
      $('email').readOnly = true;
      for (const el of document.querySelectorAll('.server')) el.hidden = true;
    } else {
      $('imap-host').required = true;
    }
    const notes = [];
    if (d.imap && d.imap.pinned_ca) notes.push('Voor deze server is een eigen CA-certificaat ingesteld; dat blijft zolang de server hetzelfde blijft.');
    if (d.imap && d.smtp && d.smtp.username !== d.imap.username) notes.push(`Voor verzenden (SMTP) is een aparte gebruikersnaam ingesteld (${d.smtp.username}); die blijft zoals hij is.`);
    if (d.has_smtp_password) notes.push('Er is een apart SMTP-wachtwoord opgeslagen; een nieuw wachtwoord hier geldt alleen voor ontvangen (IMAP). Wijzig het SMTP-wachtwoord in een terminal: mailpilot accounts password ' + d.id + ' --smtp.');
    $('notes').textContent = notes.join(' ');
    $('notes').hidden = notes.length === 0;
    $('confirm-text').textContent = `Account '${d.display_name || d.id}' (${d.email}) echt uit MailPilot verwijderen?`;
    $('danger').hidden = false;
  }

  // Does the form differ from what is stored? (The connection test uses what is stored.)
  function formDirty() {
    if (!details) return false;
    const f = formValues();
    const imap = details.imap || {};
    const smtp = details.smtp || {};
    const smtpHost = f.smtp_host || f.imap_host;
    return $('password').value !== ''
      || f.email !== details.email || f.display_name !== details.display_name
      || f.sender_name !== details.sender_name || f.signature.trimEnd() !== details.signature
      || (details.provider !== 'gmail' && (
        f.imap_host.toLowerCase() !== (imap.host || '').toLowerCase() || f.imap_port !== imap.port
        || f.imap_security !== imap.security || (f.username || f.email) !== imap.username
        || smtpHost.toLowerCase() !== (smtp.host || '').toLowerCase() || f.smtp_port !== smtp.port
        || f.smtp_security !== smtp.security));
  }

  // Would this change point MailPilot at another mailbox? Then a warning first.
  function mailboxChanges(f) {
    if (!details || details.provider === 'gmail') return false;
    const imap = details.imap || {};
    const user = f.username || f.email;
    return f.email.toLowerCase() !== (details.email || '').toLowerCase()
      || f.imap_host.toLowerCase() !== (imap.host || '').toLowerCase()
      || f.imap_port !== imap.port || f.imap_security !== imap.security || user !== imap.username;
  }

  async function submitEdit() {
    const form = formValues();
    const pw = $('password').value;
    form.password = pw ? pw : null;
    $('password').value = '';
    if (mailboxChanges(form) && !$('form').dataset.confirmed) {
      clearResult();
      line('U wijzigt het adres of de ontvangstserver. MailPilot leegt dan de lokale kopie van dit account en haalt de mail opnieuw op. Openstaande verzendvoorstellen met het oude adres worden niet meer uitgevoerd.', 'error');
      line('Klik nogmaals op Opslaan om door te gaan.');
      $('form').dataset.confirmed = 'yes';
      if (pw) $('password').value = pw; // keep what was typed for the second click
      form.password = null;
      return;
    }
    delete $('form').dataset.confirmed;
    clearResult();
    line('Opslaan…');
    let r;
    try {
      r = await invoke('account_update', { form });
    } catch (err) {
      clearResult();
      line(String(err), 'error');
      if (pw) {
        line('Uw nieuwe wachtwoord is niet opgeslagen. Typ het opnieuw voordat u weer op Opslaan klikt.');
        $('password').focus();
      }
      return;
    } finally {
      form.password = null;
    }
    clearResult();
    const what = r.changed.slice();
    if (r.password_changed) what.push('wachtwoord');
    const warn = () => { for (const w of r.warnings || []) line(w, 'error'); };
    if (what.length === 0) {
      line('Er was niets gewijzigd.');
      return;
    }
    // Reload what is now stored, so a second save compares against the new settings.
    try {
      const m = await invoke('account_window_mode');
      if (m.details) { details = m.details; fill(details); }
    } catch { /* the save itself succeeded */ }
    const header = `Opgeslagen: ${what.join(', ')}.`;
    const connection = r.password_changed || what.some((w) => w === 'e-mailadres' || w === 'IMAP-server' || w === 'SMTP-server');
    if (connection && details && details.provider !== 'gmail') {
      const t = await showTest(header);
      if (r.cache_reset) line('De lokale kopie is geleegd; de mail wordt opnieuw opgehaald.');
      warn();
      if (t && t.imap_ok && t.smtp_ok) line('Alles werkt. Dit venster kunt u sluiten.');
      else if (t) line('Pas de gegevens aan en klik opnieuw op Opslaan.');
    } else {
      line(header, 'ok');
      warn();
    }
  }

  // ---------- remove ----------
  $('btn-remove').addEventListener('click', () => {
    $('confirm-remove').hidden = false;
    $('btn-remove').hidden = true;
    $('btn-remove-no').focus();
  });
  $('btn-remove-no').addEventListener('click', () => {
    $('confirm-remove').hidden = true;
    $('btn-remove').hidden = false;
  });
  $('btn-remove-yes').addEventListener('click', async () => {
    if (busy) return;
    busy = true;
    $('btn-remove-yes').disabled = true;
    clearResult();
    try {
      const r = await invoke('account_remove');
      $('form').hidden = true;
      $('danger').hidden = true;
      $('title').textContent = 'Account verwijderd';
      $('intro').textContent = '';
      line('Het account is uit MailPilot verwijderd. Uw e-mail bij de provider is niet aangeraakt.', 'ok');
      if (r.google_revoked === true) line('De toegang bij Google is ingetrokken.');
      if (r.google_revoked === false) line('Intrekken bij Google lukte niet; doe dit zo nodig via myaccount.google.com/permissions.', 'error');
      for (const w of r.warnings || []) line(w, 'error');
      const actions = document.createElement('div');
      actions.className = 'actions';
      actions.append(button('Sluiten', 'primary', () => closeSelf()));
      $('result').appendChild(actions);
    } catch (err) {
      line(String(err), 'error');
      $('btn-remove-yes').disabled = false;
    } finally {
      busy = false;
    }
  });

  // ---------- wiring ----------
  $('form').addEventListener('submit', async (e) => {
    e.preventDefault();
    if (busy) return;
    busy = true;
    $('btn-add').disabled = true;
    try {
      if (mode === 'edit') await submitEdit();
      else await submitAdd();
    } finally {
      busy = false;
      $('btn-add').disabled = false;
    }
  });
  // Any change after the mailbox warning asks again.
  $('form').addEventListener('input', (e) => {
    if (e.target && e.target.id !== 'password') delete $('form').dataset.confirmed;
  });
  $('btn-test').addEventListener('click', async () => {
    if (busy) return;
    busy = true;
    $('btn-test').disabled = true;
    clearResult();
    if (mode === 'edit' && formDirty()) {
      line('U heeft iets gewijzigd. De test gebruikt de opgeslagen gegevens: klik eerst op Opslaan (dan wordt er ook getest).');
      busy = false;
      $('btn-test').disabled = false;
      return;
    }
    try { await showTest(null); } finally { busy = false; $('btn-test').disabled = false; }
  });
  $('btn-close').addEventListener('click', () => closeSelf());
  document.addEventListener('contextmenu', (e) => e.preventDefault());
  document.addEventListener('keydown', (e) => {
    const k = (e.key || '').toLowerCase();
    if (((e.ctrlKey || e.metaKey) && (k === 'r' || k === 'p')) || e.key === 'F5') e.preventDefault();
    if (e.key === 'Escape' && !$('confirm-remove').hidden) $('btn-remove-no').click();
  });

  (async () => {
    try {
      const m = await invoke('account_window_mode');
      mode = m.mode;
      if (mode === 'edit' && m.details) setupEdit(m.details);
      else { $('password').required = true; $('imap-host').required = true; }
      $('form').hidden = false;
      (mode === 'edit' ? $('sender-name') : $('email')).focus();
    } catch (err) {
      line(String(err), 'error');
    }
  })();
})();
