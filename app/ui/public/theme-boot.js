// Sets <html data-theme> before the first paint, so a dark setup never flashes light paper while the app loads.
// A plain blocking script (the CSP allows only 'self' scripts, no inline ones). src/stores/theme.ts owns the theme
// afterwards; keep the storage key, the names and the rule here in step with it.
(function () {
  var themes = { light: 'paper', dark: 'night', indigo: 'indigo', blueprint: 'blueprint', nocturne: 'nocturne', whiteboard: 'whiteboard' };
  var pref = null;
  try {
    pref = window.localStorage.getItem('workdesk.theme');
  } catch (e) {
    // Storage unavailable: follow the system.
  }
  var systemDark = !!(window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
  var theme = pref && Object.prototype.hasOwnProperty.call(themes, pref) ? themes[pref] : systemDark ? 'night' : 'paper';
  document.documentElement.setAttribute('data-theme', theme);
})();
