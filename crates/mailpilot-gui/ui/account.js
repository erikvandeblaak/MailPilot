// MailPilot account window. Sends the form (including the password) straight to Rust, which
// stores the password in the OS keyring. Text is shown with textContent only.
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
  }
  function clearResult() { while ($('result').firstChild) $('result').removeChild($('result').firstChild); }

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

  $('form').addEventListener('submit', async (e) => {
    e.preventDefault();
    if (busy) return;
    busy = true;
    $('btn-add').disabled = true;
    clearResult();
    line('Account opslaan en verbinding testen… (er wordt niets verzonden)');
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
    // The page keeps the password no longer than needed.
    $('password').value = '';
    try {
      const r = await invoke('account_add', { form });
      form.password = '';
      clearResult();
      line(`Account '${r.id}' is opgeslagen.`, 'ok');
      line(r.imap_ok ? '✓ Ontvangen (IMAP): verbinding en inloggen gelukt.' : `✗ Ontvangen (IMAP): ${r.imap_error}`, r.imap_ok ? 'ok' : 'error');
      line(r.smtp_ok ? '✓ Verzenden (SMTP): verbinding en inloggen gelukt (niets verzonden).' : `✗ Verzenden (SMTP): ${r.smtp_error}`, r.smtp_ok ? 'ok' : 'error');
      if (r.imap_ok && r.smtp_ok) line('Klaar. U kunt dit venster sluiten; uw mail verschijnt in het hoofdvenster.');
      else line('Het account is opgeslagen. Controleer de instellingen of het wachtwoord; in een terminal kunt u "mailpilot doctor" gebruiken.');
      $('form').hidden = true;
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
