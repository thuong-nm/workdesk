// Anonymous counts for the site's admin page (DECISIONS D114): one when a page opens and one per click on a download
// button, sent to this site's own server. No cookie, and nothing that identifies the visitor is sent or stored; nothing
// at all is sent when the browser asks not to be tracked (Do Not Track, Global Privacy Control).
(function () {
  'use strict';
  if (!navigator.sendBeacon) return;
  if (navigator.doNotTrack === '1' || window.doNotTrack === '1' || navigator.globalPrivacyControl === true) return;

  function send(event) {
    try {
      navigator.sendBeacon('/v1/stats/event', JSON.stringify(event));
    } catch (e) { /* not counted */ }
  }

  send({ type: 'view', page: location.pathname });

  document.addEventListener('click', function (e) {
    var link = e.target && e.target.closest ? e.target.closest('.dl[data-os] a[data-asset]') : null;
    if (!link || link.getAttribute('aria-disabled') === 'true') return;
    send({ type: 'download', os: link.closest('.dl[data-os]').getAttribute('data-os') });
  });
})();
