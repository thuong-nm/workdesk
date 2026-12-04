// The admin page (/admin): signs in against /v1/admin/* (a session cookie the server sets, HttpOnly) and draws the
// numbers. Everything that comes from the server is put on the page as text (textContent), never as HTML.
(function () {
  'use strict';

  var API = '/v1/admin';
  var SVG = 'http://www.w3.org/2000/svg';
  var nf = new Intl.NumberFormat('vi-VN');
  var dayFmt = new Intl.DateTimeFormat('vi-VN', { day: '2-digit', month: '2-digit', timeZone: 'UTC' });
  var dateFmt = new Intl.DateTimeFormat('vi-VN', { day: '2-digit', month: '2-digit', year: 'numeric' });
  var timeFmt = new Intl.DateTimeFormat('vi-VN', { hour: '2-digit', minute: '2-digit' });
  var OS_NAMES = { windows: 'Windows', macos: 'macOS', linux: 'Linux' };

  var state = { days: 30, users: [], overview: null, loading: false };
  try {
    var saved = Number(localStorage.getItem('wd-admin-days'));
    if ([7, 30, 90].indexOf(saved) >= 0) state.days = saved;
  } catch (e) { /* storage off: keep 30 */ }

  function $(sel, root) { return (root || document).querySelector(sel); }
  function $all(sel, root) { return Array.prototype.slice.call((root || document).querySelectorAll(sel)); }

  /** An element with attributes (class, data-*, …) and children (nodes or strings, as text). */
  function el(tag, attrs, children) {
    var node = document.createElement(tag);
    if (attrs) {
      Object.keys(attrs).forEach(function (k) {
        if (attrs[k] === null || attrs[k] === undefined || attrs[k] === false) return;
        if (k === 'text') node.textContent = attrs[k];
        else node.setAttribute(k, attrs[k] === true ? '' : attrs[k]);
      });
    }
    (children || []).forEach(function (c) {
      if (c === null || c === undefined) return;
      node.appendChild(typeof c === 'string' || typeof c === 'number' ? document.createTextNode(String(c)) : c);
    });
    return node;
  }
  function svg(tag, attrs) {
    var node = document.createElementNS(SVG, tag);
    Object.keys(attrs || {}).forEach(function (k) { node.setAttribute(k, attrs[k]); });
    return node;
  }
  function num(n) { return nf.format(n || 0); }
  function day(iso) { return dayFmt.format(new Date(iso + 'T00:00:00Z')); }
  function date(ms) { return ms ? dateFmt.format(new Date(ms)) : '—'; }
  function ago(ms) {
    if (!ms) return 'chưa bao giờ';
    var s = Math.max(0, (Date.now() - ms) / 1000);
    if (s < 90) return 'vừa xong';
    if (s < 3600) return Math.round(s / 60) + ' phút trước';
    if (s < 86400 * 1.5) return Math.round(s / 3600) + ' giờ trước';
    if (s < 86400 * 45) return Math.round(s / 86400) + ' ngày trước';
    return date(ms);
  }

  // ------------------------------------------------------------------------------------------------------------
  // Server
  // ------------------------------------------------------------------------------------------------------------

  function call(method, path, body) {
    var init = { method: method, credentials: 'same-origin', cache: 'no-store', headers: {} };
    if (body !== undefined) {
      init.headers['Content-Type'] = 'application/json';
      init.body = JSON.stringify(body);
    }
    return fetch(API + path, init).then(function (res) {
      return res.text().then(function (text) {
        var data = null;
        try { data = text ? JSON.parse(text) : null; } catch (e) { data = null; }
        return { status: res.status, data: data };
      });
    });
  }
  var OFFLINE = 'Không kết nối được máy chủ. Thử lại sau.';
  var TOO_MANY = 'Thử quá nhiều lần. Đợi một phút rồi thử lại.';

  // ------------------------------------------------------------------------------------------------------------
  // Views
  // ------------------------------------------------------------------------------------------------------------

  function show(view) {
    $('[data-loading]').hidden = true;
    $all('[data-view]').forEach(function (v) { v.hidden = v.getAttribute('data-view') !== view; });
    $('[data-account]').hidden = view !== 'dashboard';
    if (view === 'login') {
      var input = $('[data-login-form] [name=username]');
      if (input) input.focus();
    }
  }
  function message(node, text) {
    node.textContent = text || '';
    node.hidden = !text;
  }
  var toastTimer = 0;
  function toast(text) {
    var t = $('[data-toast]');
    t.textContent = text;
    t.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { t.hidden = true; }, 4000);
  }

  function signedIn(username) {
    $('[data-who]').textContent = username;
    show('dashboard');
    load();
  }
  function signedOut() {
    $('[data-who]').textContent = '';
    state.users = [];
    state.overview = null;
    show('login');
  }

  // ------------------------------------------------------------------------------------------------------------
  // Tiles, charts, tables
  // ------------------------------------------------------------------------------------------------------------

  function tiles(container, items) {
    container.replaceChildren.apply(container, items.map(function (t) {
      return el('div', { class: 'admin-tile' }, [
        el('p', { class: 'admin-tile-label', text: t.label }),
        el('p', { class: 'admin-tile-value', text: t.value }),
        t.sub ? el('p', { class: 'admin-tile-sub', text: t.sub }) : null,
      ]);
    }));
  }

  function niceMax(max) {
    if (max <= 4) return 4;
    var step = Math.pow(10, Math.floor(Math.log10(max)));
    var m = [1, 2, 2.5, 5, 10].map(function (f) { return f * step; }).find(function (v) { return v >= max; });
    return m || 10 * step;
  }

  /** A bar path from the baseline up, its top corners rounded. */
  function barPath(x, y, w, h, r) {
    r = Math.max(0, Math.min(r, w / 2, h));
    return 'M' + x + ',' + (y + h) + 'V' + (y + r) + 'Q' + x + ',' + y + ' ' + (x + r) + ',' + y +
      'H' + (x + w - r) + 'Q' + (x + w) + ',' + y + ' ' + (x + w) + ',' + (y + r) + 'V' + (y + h) + 'Z';
  }

  /** One series, one axis: a bar per day, a tooltip per bar, and the numbers as a table underneath. */
  function barChart(figure, title, unit, series, key) {
    var values = series.map(function (d) { return d[key] || 0; });
    var total = values.reduce(function (a, b) { return a + b; }, 0);
    var top = niceMax(Math.max.apply(null, values.concat([0])));
    // The figure's content width (its padding is 14px a side): one SVG unit is one CSS pixel.
    var W = Math.max(240, Math.round(figure.clientWidth - 28)), H = 170, L = 34, R = 6, T = 8, B = 22;
    var plotW = W - L - R, plotH = H - T - B, n = values.length;
    var slot = plotW / n, gap = n > 60 ? 1 : 2, bw = Math.max(1, slot - gap);
    var y = function (v) { return T + plotH - (v / top) * plotH; };

    var chart = svg('svg', { viewBox: '0 0 ' + W + ' ' + H, role: 'img',
      'aria-label': title + ': tổng ' + num(total) + ' ' + unit + ' trong ' + n + ' ngày' });
    [0, top / 2, top].filter(function (v) { return Number.isInteger(v); }).forEach(function (v) {
      chart.appendChild(svg('line', { class: v === 0 ? 'baseline' : 'grid', x1: L, x2: W - R, y1: y(v), y2: y(v) }));
      var label = svg('text', { class: 'tick', x: L - 6, y: y(v) + 4, 'text-anchor': 'end' });
      label.textContent = num(v);
      chart.appendChild(label);
    });
    var marks = values.map(function (v, i) {
      var x = L + i * slot + gap / 2;
      var hit = svg('rect', { class: 'hit', x: L + i * slot, y: T, width: slot, height: plotH });
      chart.appendChild(hit);
      var bar = null;
      if (v > 0) {
        var h = Math.max(1, plotH - (y(v) - T));
        bar = svg('path', { class: 'bar', d: barPath(x, T + plotH - h, bw, h, 4) });
        chart.appendChild(bar);
      }
      return { hit: hit, bar: bar };
    });
    // Dates under the first, middle and last day.
    [0, Math.floor((n - 1) / 2), n - 1].filter(function (i, k, a) { return a.indexOf(i) === k; }).forEach(function (i) {
      var anchor = i === 0 ? 'start' : i === n - 1 ? 'end' : 'middle';
      var x = i === 0 ? L : i === n - 1 ? W - R : L + (i + 0.5) * slot;
      var label = svg('text', { class: 'tick', x: x, y: H - 6, 'text-anchor': anchor });
      label.textContent = day(series[i].day);
      chart.appendChild(label);
    });
    if (total === 0) {
      var empty = svg('text', { class: 'empty', x: L + plotW / 2, y: T + plotH / 2, 'text-anchor': 'middle' });
      empty.textContent = 'Chưa có số liệu trong khoảng này';
      chart.appendChild(empty);
    }

    var tip = el('div', { class: 'admin-tip', hidden: true });
    var active = -1;
    function point(i) {
      if (active >= 0) {
        marks[active].hit.classList.remove('is-active');
        if (marks[active].bar) marks[active].bar.classList.remove('is-active');
      }
      active = i;
      if (i < 0) { tip.hidden = true; return; }
      marks[i].hit.classList.add('is-active');
      if (marks[i].bar) marks[i].bar.classList.add('is-active');
      tip.textContent = day(series[i].day) + ': ' + num(values[i]) + ' ' + unit;
      tip.hidden = false;
      var box = chart.getBoundingClientRect(), fig = figure.getBoundingClientRect();
      var cx = box.left - fig.left + ((L + (i + 0.5) * slot) / W) * box.width;
      var half = tip.offsetWidth / 2 + 4;
      tip.style.left = Math.min(Math.max(cx, half), fig.width - half) + 'px';
    }
    chart.addEventListener('pointermove', function (e) {
      var box = chart.getBoundingClientRect();
      var i = Math.floor((((e.clientX - box.left) / box.width) * W - L) / slot);
      point(i >= 0 && i < n ? i : -1);
    });
    chart.addEventListener('pointerleave', function () { point(-1); });

    var rows = series.map(function (d, i) {
      return el('tr', null, [el('td', { text: day(d.day) }), el('td', { class: 'num', text: num(values[i]) })]);
    }).reverse();
    var table = el('table', { class: 'admin-table' }, [
      el('thead', null, [el('tr', null, [el('th', { text: 'Ngày' }), el('th', { class: 'num', text: unit })])]),
      el('tbody', null, rows),
    ]);

    figure.replaceChildren(
      el('div', { class: 'admin-chart-head' }, [
        el('figcaption', { class: 'admin-chart-title', text: title }),
        el('span', { class: 'admin-chart-total', text: 'tổng ' + num(total) }),
      ]),
      chart,
      tip,
      el('details', null, [el('summary', { text: 'Xem dạng bảng' }), el('div', { class: 'admin-table-wrap' }, [table])])
    );
  }

  function table(node, head, rows, foot, caption) {
    var cells = function (tag, values) {
      return el('tr', null, values.map(function (v, i) {
        var c = typeof v === 'object' && v !== null && !(v instanceof Node) ? v : { text: v };
        var cls = (head[i].num ? 'num ' : '') + (c.cls || '');
        var td = el(tag, { class: cls.trim() || null });
        if (c.node) td.appendChild(c.node); else td.textContent = c.text === undefined ? '' : String(c.text);
        if (c.title) td.title = c.title;
        return td;
      }));
    };
    var parts = [el('thead', null, [cells('th', head.map(function (h) { return h.label; }))])];
    parts.push(el('tbody', null, rows.length ? rows.map(function (r) { return cells('td', r); })
      : [el('tr', null, [el('td', { class: 'muted', colspan: head.length, text: 'Chưa có số liệu.' })])]));
    if (foot) parts.push(el('tfoot', null, [cells('td', foot)]));
    if (caption) parts.unshift(el('caption', { text: caption }));
    node.replaceChildren.apply(node, parts);
  }

  // ------------------------------------------------------------------------------------------------------------
  // Rendering
  // ------------------------------------------------------------------------------------------------------------

  function renderOverview(o) {
    $('[data-meta]').textContent = 'Từ ' + day(o.from) + ' đến ' + day(o.to) + ' (ngày theo giờ UTC) · cập nhật lúc ' +
      timeFmt.format(new Date(o.generated_at));

    var site = o.site;
    tiles($('[data-tiles="site"]'), [
      { label: 'Lượt xem trang', value: num(site.views), sub: o.days + ' ngày qua' },
      { label: 'Khách (theo ngày)', value: num(site.visitors), sub: o.days + ' ngày qua' },
      { label: 'Lượt bấm tải', value: num(site.downloads), sub: o.days + ' ngày qua' },
    ]);
    drawCharts(o);

    var pageNames = { '/': 'Trang chủ (/)', '/privacy': 'Chính sách (/privacy)', '/invite': 'Lời mời (/invite)' };
    var pages = Object.keys(site.pages).sort(function (a, b) { return site.pages[b] - site.pages[a]; });
    table($('[data-table="pages"]'), [{ label: 'Trang' }, { label: 'Lượt xem', num: true }],
      pages.map(function (p) { return [pageNames[p] || p, num(site.pages[p])]; }));
    var oses = Object.keys(site.download_os).sort(function (a, b) { return site.download_os[b] - site.download_os[a]; });
    table($('[data-table="os"]'), [{ label: 'Hệ điều hành' }, { label: 'Lượt bấm', num: true }],
      oses.map(function (k) { return [OS_NAMES[k] || k, num(site.download_os[k])]; }));

    renderGithub(o.github);

    var u = o.users;
    tiles($('[data-tiles="users"]'), [
      { label: 'Tài khoản', value: num(u.total), sub: '+' + num(u.new) + ' trong ' + o.days + ' ngày' },
      { label: 'Hoạt động 24 giờ', value: num(u.active_1d) },
      { label: 'Hoạt động 7 ngày', value: num(u.active_7d) },
      { label: 'Hoạt động 30 ngày', value: num(u.active_30d) },
      { label: 'Thiết bị đang đăng nhập', value: num(u.devices) },
      { label: 'Dự án chia sẻ', value: num(u.projects) },
      { label: 'Bản ghi đã đồng bộ', value: num(u.records), sub: 'thẻ, ghi chú, cột…' },
    ]);
  }

  function drawCharts(o) {
    barChart($('[data-chart="views"]'), 'Lượt xem trang mỗi ngày', 'lượt xem', o.series, 'views');
    barChart($('[data-chart="visitors"]'), 'Khách mỗi ngày', 'khách', o.series, 'visitors');
    barChart($('[data-chart="downloads"]'), 'Lượt bấm tải mỗi ngày', 'lượt bấm', o.series, 'downloads');
    barChart($('[data-chart="signups"]'), 'Tài khoản mới mỗi ngày', 'tài khoản', o.series, 'signups');
  }

  function renderGithub(g) {
    var meta = $('[data-github-meta]');
    var node = $('[data-table="github"]');
    if (!g) {
      meta.textContent = 'Máy chủ không đọc số liệu GitHub (STATS_GITHUB_REPO=none).';
      node.replaceChildren();
      return;
    }
    var when = g.fetched_at ? 'Đọc từ GitHub (' + g.repo + ') lúc ' + timeFmt.format(new Date(g.fetched_at)) +
      ', làm mới mỗi 15 phút.' : 'Chưa đọc được số liệu từ GitHub (' + g.repo + ').';
    meta.textContent = when + (g.error ? ' Lần thử gần nhất lỗi: ' + g.error : '');
    var cols = ['windows', 'macos', 'macos_update', 'linux', 'feed'];
    var head = [
      { label: 'Phiên bản' }, { label: 'Ngày phát hành' },
      { label: 'Windows', num: true }, { label: 'macOS (.dmg)', num: true }, { label: 'macOS (cập nhật)', num: true },
      { label: 'Linux', num: true }, { label: 'Kiểm tra cập nhật', num: true }, { label: 'Tổng file tải', num: true },
    ];
    var sums = cols.map(function () { return 0; });
    var rows = g.releases.map(function (r) {
      var counts = cols.map(function (kind) {
        return r.assets.filter(function (a) { return a.kind === kind; })
          .reduce(function (s, a) { return s + a.downloads; }, 0);
      });
      counts.forEach(function (c, i) { sums[i] += c; });
      var files = counts[0] + counts[1] + counts[2] + counts[3];
      var tag = el('span', null, [r.tag, r.prerelease ? el('span', { class: 'admin-tag-pre', text: 'thử nghiệm' }) : null]);
      return [{ node: tag, cls: 'nowrap' }, { text: date(r.published_at), cls: 'nowrap' }]
        .concat(counts.map(num)).concat([num(files)]);
    });
    var foot = g.releases.length ? ['Tổng', ''].concat(sums.map(num)).concat([num(sums[0] + sums[1] + sums[2] + sums[3])]) : null;
    table(node, head, rows, foot, 'Không tính file chữ ký (.sig). “Tổng file tải” không gồm lượt kiểm tra cập nhật.');
  }

  function renderUsers() {
    var q = ($('[data-user-search]').value || '').trim().toLowerCase();
    var list = state.users.filter(function (u) {
      return !q || u.email.toLowerCase().indexOf(q) >= 0 || (u.name || '').toLowerCase().indexOf(q) >= 0;
    });
    var head = [
      { label: 'Email' }, { label: 'Tên' }, { label: 'Tạo ngày' }, { label: 'Hoạt động gần nhất' },
      { label: 'Thiết bị', num: true }, { label: 'Bản ghi', num: true }, { label: 'Dự án', num: true },
    ];
    table($('[data-table="users"]'), head, list.map(function (u) {
      return [
        { text: u.email, cls: 'wrap-anywhere' },
        { text: u.name || '—' },
        { text: date(u.created_at), cls: 'nowrap' },
        { text: ago(u.last_seen_at), cls: 'nowrap', title: u.last_seen_at ? new Date(u.last_seen_at).toLocaleString('vi-VN') : '' },
        num(u.devices), num(u.records), num(u.projects),
      ];
    }));
  }

  function load() {
    if (state.loading) return;
    state.loading = true;
    var refresh = $('[data-refresh]');
    refresh.disabled = true;
    $all('[data-days]').forEach(function (b) {
      b.setAttribute('aria-pressed', String(Number(b.getAttribute('data-days')) === state.days));
    });
    var error = $('[data-dashboard-error]');
    Promise.all([call('GET', '/overview?days=' + state.days), call('GET', '/users')])
      .then(function (r) {
        if (r[0].status === 401 || r[1].status === 401) { signedOut(); return; }
        if (r[0].status !== 200 || r[1].status !== 200) {
          message(error, 'Máy chủ trả lỗi ' + (r[0].status !== 200 ? r[0].status : r[1].status) + '. Thử tải lại.');
          return;
        }
        message(error, '');
        state.overview = r[0].data;
        renderOverview(r[0].data);
        state.users = r[1].data.users;
        $('[data-users-title]').textContent = 'Danh sách tài khoản (' + num(r[1].data.total) + ')';
        renderUsers();
      })
      .catch(function () { message(error, OFFLINE); })
      .then(function () {
        state.loading = false;
        refresh.disabled = false;
      });
  }

  // ------------------------------------------------------------------------------------------------------------
  // Events
  // ------------------------------------------------------------------------------------------------------------

  $('[data-login-form]').addEventListener('submit', function (e) {
    e.preventDefault();
    var form = e.currentTarget;
    var error = $('[data-login-error]');
    var username = form.elements.username.value.trim();
    var password = form.elements.password.value;
    if (!username || !password) { message(error, 'Nhập tên đăng nhập và mật khẩu.'); return; }
    var button = form.querySelector('button[type=submit]');
    button.disabled = true;
    call('POST', '/login', { username: username, password: password })
      .then(function (r) {
        if (r.status === 200) {
          form.reset();
          message(error, '');
          signedIn(r.data.username);
        } else if (r.status === 401) {
          message(error, 'Sai tên đăng nhập hoặc mật khẩu.');
          form.elements.password.select();
        } else if (r.status === 429) {
          message(error, TOO_MANY);
        } else {
          message(error, 'Máy chủ trả lỗi ' + r.status + '.');
        }
      })
      .catch(function () { message(error, OFFLINE); })
      .then(function () { button.disabled = false; });
  });

  $('[data-logout]').addEventListener('click', function () {
    call('POST', '/logout', {}).catch(function () { /* signed out locally anyway */ }).then(signedOut);
  });

  $('[data-refresh]').addEventListener('click', load);
  $all('[data-days]').forEach(function (b) {
    b.addEventListener('click', function () {
      state.days = Number(b.getAttribute('data-days'));
      try { localStorage.setItem('wd-admin-days', String(state.days)); } catch (e) { /* not kept */ }
      load();
    });
  });
  $('[data-user-search]').addEventListener('input', renderUsers);
  var resizeTimer = 0, lastWidth = window.innerWidth;
  window.addEventListener('resize', function () {
    if (window.innerWidth === lastWidth) return;
    lastWidth = window.innerWidth;
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(function () {
      if (state.overview && !$('[data-view="dashboard"]').hidden) drawCharts(state.overview);
    }, 150);
  });

  var dialog = $('[data-password-dialog]');
  var pwForm = $('[data-password-form]');
  var pwError = $('[data-password-error]');
  $('[data-open-password]').addEventListener('click', function () {
    pwForm.reset();
    message(pwError, '');
    dialog.showModal();
  });
  $('[data-close-password]').addEventListener('click', function () { dialog.close(); });
  pwForm.addEventListener('submit', function (e) {
    e.preventDefault();
    var f = pwForm.elements;
    if (f['new'].value.length < 8) { message(pwError, 'Mật khẩu mới phải có ít nhất 8 ký tự.'); return; }
    if (f['new'].value !== f.confirm.value) { message(pwError, 'Hai lần nhập mật khẩu mới không khớp.'); return; }
    var button = pwForm.querySelector('button[type=submit]');
    button.disabled = true;
    call('POST', '/password', { current: f.current.value, 'new': f['new'].value })
      .then(function (r) {
        if (r.status === 204) {
          dialog.close();
          toast('Đã đổi mật khẩu. Các phiên đăng nhập khác đã bị đăng xuất.');
        } else if (r.status === 401) {
          dialog.close();
          signedOut();
        } else if (r.status === 429) {
          message(pwError, TOO_MANY);
        } else {
          var fields = (r.data && r.data.error && r.data.error.fields) || {};
          message(pwError, fields.current ? 'Mật khẩu hiện tại không đúng.'
            : fields['new'] ? 'Mật khẩu mới không hợp lệ (8 đến 256 ký tự, không chỉ có dấu cách).'
              : 'Máy chủ trả lỗi ' + r.status + '.');
        }
      })
      .catch(function () { message(pwError, OFFLINE); })
      .then(function () { button.disabled = false; });
  });

  call('GET', '/me')
    .then(function (r) {
      if (r.status === 200) signedIn(r.data.username);
      else signedOut();
    })
    .catch(function () {
      signedOut();
      message($('[data-login-error]'), OFFLINE);
    });
})();
