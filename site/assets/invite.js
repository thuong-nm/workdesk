// /invite#<project id>: the page the invitation email links to (DECISIONS D101). It asks the browser to open
// workdesk://project/<id>, which the installed app handles; if the page is still in front a moment later (no app took
// the link, or the browser still waits for an answer), it goes on to the download section. Nothing is sent anywhere:
// the project id stays in the fragment, which never reaches a server.
(function () {
  'use strict';
  var WAIT_MS = 2500;
  var id = decodeURIComponent(location.hash.replace(/^#/, '')).trim().toLowerCase();
  var valid = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(id);
  var title = document.querySelector('[data-invite-title]');
  var detail = document.querySelector('[data-invite-detail]');
  var open = document.querySelector('[data-invite-open]');

  if (!valid) {
    title.textContent = 'This link is incomplete';
    detail.textContent = 'Open the project from the invitation in Workdesk instead: it waits under the bell once you sign in. Don’t have Workdesk yet? Download it below.';
    open.hidden = true;
    return;
  }

  var link = 'workdesk://project/' + id;
  open.href = link;

  // Firefox shows an error page for a scheme nothing handles (and this site's CSP allows no frame to try it in), so
  // there the person chooses: open, or download.
  if (/firefox\//i.test(navigator.userAgent)) {
    title.textContent = 'Open the project in Workdesk';
    detail.textContent = 'Workdesk opens on the project. Don\u2019t have it yet? Download it: it\u2019s free.';
    return;
  }

  // The app took the link when the page loses the focus or goes to the background (the browser's "Open Workdesk?"
  // prompt also takes the focus): then the page stays put.
  var answered = false;
  function onLeave() {
    answered = true;
  }
  window.addEventListener('blur', onLeave);
  window.addEventListener('pagehide', onLeave);
  document.addEventListener('visibilitychange', function () {
    if (document.hidden) onLeave();
  });

  window.setTimeout(function () {
    if (answered || document.hidden || !document.hasFocus()) {
      title.textContent = 'Workdesk is opening the project';
      detail.textContent = 'You can close this tab. Nothing happened? Use the button again, or download Workdesk.';
      return;
    }
    location.replace('/#download');
  }, WAIT_MS);

  location.href = link;
})();
