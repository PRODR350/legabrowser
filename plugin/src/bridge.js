// Présente à l'interface web le même pont que l'application Windows.
window.LS_DESKTOP = true;
// Ouvre ce qui n'existe que dans le plugin (générateur d'accords).
window.LS_PLUGIN = true;
window.ipc = { postMessage: (message) => window.__JUCE__.backend.emitEvent('ls', message) };

window.LS_tempo = (bpm) => {
  const field = document.getElementById('project-bpm');
  if (!field) return false;
  field.value = String(Math.round(bpm * 1000) / 1000);
  field.readOnly = true;
  field.title = 'Tempo lu dans le projet';
  field.dispatchEvent(new Event('input'));
  return true;
};

addEventListener('DOMContentLoaded', () => {
  const style = document.createElement('style');
  // Ces réglages ouvrent des dialogues propres à l'application Windows.
  style.textContent = '[data-native],#pick-library,#mount-options,#use-library{display:none!important}';
  document.head.append(style);
});
