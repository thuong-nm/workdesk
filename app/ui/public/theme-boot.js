// Sets <html data-theme> before the first paint, so a dark setup never flashes light paper while the app loads.
// A plain blocking script (the CSP allows only 'self' scripts, no inline ones). src/stores/theme.ts owns the theme
// afterwards; keep the storage key and the rule here in step with it.
(function () {
  var pref = null;
  try {
    pref = window.localStorage.getItem('workdesk.theme');
  } catch (e) {
    // Storage unavailable: follow the system.
  }
  var systemDark = !!(window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
  var dark = pref === 'dark' || (pref !== 'light' && systemDark);
  document.documentElement.setAttribute('data-theme', dark ? 'night' : 'paper');
})();
