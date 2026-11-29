// Phase-0 self-test, approval window: may call approval_probe, nothing else.
'use strict';
(async () => {
  const { invoke } = window.__TAURI__.core;
  try { await invoke('approval_probe'); } catch (e) { /* recorded in Rust */ }
  try { await invoke('selftest_report', { what: 'approval-report', detail: 'must be denied' }); } catch (e) { /* expected */ }
})();
