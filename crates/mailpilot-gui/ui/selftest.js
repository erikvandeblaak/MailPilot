// Phase-0 self-test, main window. Every attempt below is reported to Rust; Rust decides.
'use strict';
(async () => {
  const { invoke, convertFileSrc } = window.__TAURI__.core;
  const report = async (what, detail) => {
    try { await invoke('selftest_report', { what, detail: String(detail) }); } catch (e) { /* ignore */ }
  };
  await report('main-ready', 'ipc ok');
  try { await fetch('https://example.com/'); await report('main-fetch', 'allowed'); }
  catch (e) { await report('main-fetch', 'blocked'); }
  try { await invoke('approval_probe'); await report('main-approval-probe', 'allowed'); }
  catch (e) { await report('main-approval-probe', 'denied: ' + e); }
  const img = new Image();
  img.onload = () => report('main-img', 'loaded');
  img.onerror = () => report('main-img', 'blocked');
  img.src = 'https://example.com/pixel.png';
  for (const [id, sandbox] of [['sandboxed', ''], ['control', 'allow-scripts']]) {
    const f = document.createElement('iframe');
    f.setAttribute('sandbox', sandbox);
    f.src = convertFileSrc('selftest/' + id, 'mailview');
    f.width = 300; f.height = 120;
    document.body.appendChild(f);
  }
  await report('frames-src', convertFileSrc('selftest/sandboxed', 'mailview'));
  setTimeout(() => {
    let r = 'threw';
    try { r = window.open('https://example.com/popup') === null ? 'null' : 'window'; } catch (e) { r = 'threw'; }
    report('main-window-open', r);
  }, 4000);
  setTimeout(() => { location.href = 'https://example.com/navigate'; }, 6000);
})();
