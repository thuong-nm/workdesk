// Small progressive enhancements; every page works without them.
//  - marks the download that fits this computer,
//  - asks GitHub's public API for the latest release: direct download links and the version when there is one, a
//    "first release is on its way" note when there is none, nothing changed when GitHub cannot be reached,
//  - shows whether the sync server answers (/healthz on this site),
//  - copy buttons for commands.
(function () {
  'use strict';
  var REPO = 'thuong-nm/workdesk';
  var NAMES = { windows: 'Windows', macos: 'macOS', linux: 'Linux' };

  function detectOs() {
    var ua = navigator.userAgent || '';
    var platform = (navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || '';
    if (/android|iphone|ipad|ipod/i.test(ua) || (/mac/i.test(platform) && navigator.maxTouchPoints > 1)) return null;
    if (/win/i.test(platform) || /windows/i.test(ua)) return 'windows';
    if (/mac/i.test(platform) || /mac os x/i.test(ua)) return 'macos';
    if (/linux/i.test(platform) || /linux/i.test(ua)) return 'linux';
    return null;
  }

  var os = detectOs();
  if (os) {
    var card = document.querySelector('.dl[data-os="' + os + '"]');
    if (card) card.classList.add('is-yours');
    var hero = document.querySelector('[data-hero-download] span');
    if (hero) hero.textContent = 'Download for ' + NAMES[os];
  }

  if (document.querySelector('.dl[data-os]') && window.fetch) {
    fetch('https://api.github.com/repos/' + REPO + '/releases/latest', {
      headers: { Accept: 'application/vnd.github+json' },
      credentials: 'omit',
      referrerPolicy: 'no-referrer',
    })
      .then(function (r) {
        if (r.status === 404) return null;
        if (!r.ok) throw new Error('GitHub answered ' + r.status);
        return r.json();
      })
      .then(function (release) {
        if (!release) {
          document.documentElement.setAttribute('data-release', 'none');
          var links = document.querySelectorAll('.dl a[data-asset]');
          for (var i = 0; i < links.length; i++) {
            links[i].removeAttribute('href');
            links[i].setAttribute('aria-disabled', 'true');
            links[i].setAttribute('role', 'link');
            links[i].querySelector('span').textContent = 'Not released yet';
          }
          return;
        }
        var assets = release.assets || [];
        var buttons = document.querySelectorAll('.dl a[data-asset]');
        for (var j = 0; j < buttons.length; j++) {
          var name = buttons[j].getAttribute('data-asset');
          for (var k = 0; k < assets.length; k++) {
            if (assets[k].name === name && /^https:\/\/github\.com\//.test(assets[k].browser_download_url)) {
              buttons[j].href = assets[k].browser_download_url;
            }
          }
        }
        var line = document.querySelector('[data-release-line]');
        var tag = String(release.tag_name || '').replace(/^v/, '');
        if (line && tag) {
          var date = release.published_at ? new Date(release.published_at) : null;
          line.textContent = 'Latest version: ' + tag +
            (date && !isNaN(date) ? ', released ' + date.toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' }) : '');
          line.hidden = false;
        }
      })
      .catch(function () { /* keep the links to the releases page */ });
  }

  var health = document.querySelectorAll('[data-health]');
  if (health.length && window.fetch) {
    var show = function (state, text) {
      for (var i = 0; i < health.length; i++) {
        health[i].setAttribute('data-state', state);
        health[i].querySelector('[data-health-text]').textContent = text;
      }
    };
    fetch('/healthz', { cache: 'no-store' })
      .then(function (r) { if (!r.ok) throw new Error(String(r.status)); return r.json(); })
      .then(function (body) {
        if (body && body.status === 'ok') show('online', 'Sync server online');
        else throw new Error('not ok');
      })
      .catch(function () { show('offline', 'Sync server unreachable right now'); });
  }

  var copies = document.querySelectorAll('[data-copy]');
  for (var c = 0; c < copies.length; c++) {
    (function (button) {
      if (!navigator.clipboard) return;
      button.hidden = false;
      button.addEventListener('click', function () {
        var source = document.getElementById(button.getAttribute('data-copy'));
        var label = button.querySelector('span');
        navigator.clipboard.writeText(source.textContent.trim()).then(function () {
          label.textContent = 'Copied';
          setTimeout(function () { label.textContent = 'Copy'; }, 1600);
        });
      });
    })(copies[c]);
  }
})();
