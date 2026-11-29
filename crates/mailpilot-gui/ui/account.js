// MailPilot account window. Sends the form (including the password) straight to Rust, which
// stores the password in the OS keyring; the connection test is a separate step without the
// password. Text is shown with textContent only.
'use strict';
(() => {
  const { invoke } = window.__TAURI__.core;
  const $ = (id) => document.getElementById(id);
  let busy = false;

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

  async function testAccount(id) {
    line('Verbinding testen… (inloggen zonder iets te verzenden)');
    let t;
    try { t = await invoke('account_test'); } catch (err) { line(String(err), 'error'); return; }
    clearResult();
    line(`Account '${id}' is opgeslagen.`, 'ok');
    line(t.imap_ok ? '✓ Ontvangen (IMAP): verbinden en inloggen gelukt.' : `✗ Ontvangen (IMAP): ${t.imap_error}`, t.imap_ok ? 'ok' : 'error');
    line(t.smtp_ok ? '✓ Verzenden (SMTP): verbinden en inloggen gelukt (niets verzonden).' : `✗ Verzenden (SMTP): ${t.smtp_error}`, t.smtp_ok ? 'ok' : 'error');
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
      button('Toch bewaren', '', () => window.close()),
    );
    $('result').appendChild(actions);
  }

  $('form').addEventListener('submit', async (e) => {
    e.preventDefault();
    if (busy) return;
    busy = true;
    $('btn-add').disabled = true;
    clearResult();
    line('Account opslaan…');
    const form = {
      id: $('id').value.trim(),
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
      password: $('password').value,
    };
    // The field is cleared at once; on a retry the user types the password again.
    $('password').value = '';
    try {
      const r = await invoke('account_add', { form });
      form.password = '';
      $('form').hidden = true;
      clearResult();
      await testAccount(r.id);
    } catch (err) {
      form.password = '';
      clearResult();
      line(String(err), 'error');
      $('password').focus();
    } finally {
      busy = false;
      $('btn-add').disabled = false;
    }
  });
  $('btn-close').addEventListener('click', () => window.close());
  document.addEventListener('contextmenu', (e) => e.preventDefault());
  document.addEventListener('keydown', (e) => {
    const k = (e.key || '').toLowerCase();
    if ((e.ctrlKey && (k === 'r' || k === 'p')) || e.key === 'F5') e.preventDefault();
  });
  $('email').focus();
})();
