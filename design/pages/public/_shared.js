/* My-CMS public reader site — shared mockup chrome + behaviour.
   Load in <head> (not deferred) so the theme is applied before first paint. */
(function () {
  var root = document.documentElement;
  var stored = null;
  try { stored = localStorage.getItem('reader-theme'); } catch (e) { /* storage blocked: in-memory only */ }
  var mq = window.matchMedia('(prefers-color-scheme: dark)');
  root.setAttribute('data-theme', stored || (mq.matches ? 'dark' : 'light'));

  var icon = {
    moon: '<svg class="od-icon icon-moon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>',
    sun: '<svg class="od-icon icon-sun" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>',
    menu: '<svg class="od-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" aria-hidden="true"><path d="M4 7h16M4 12h16M4 17h16"/></svg>'
  };
  var avatar = '<svg class="avatar" viewBox="0 0 36 36" aria-hidden="true"><circle class="av-bg" cx="18" cy="18" r="18"/><circle class="av-acc" cx="27" cy="9" r="2.5"/><circle class="av-fig" cx="18" cy="14" r="6"/><path class="av-fig" d="M6 33c1.5-6.5 6-10 12-10s10.5 3.5 12 10a18 18 0 0 1-24 0z"/></svg>';

  var pages = [
    { id: 'home', href: 'home.html', label: 'Home' },
    { id: 'categories', href: 'categories.html', label: 'Categories' },
    { id: 'about', href: 'about.html', label: 'About' }
  ];

  function navLinks(current) {
    return pages.map(function (p) {
      return '<li><a href="' + p.href + '"' + (p.id === current ? ' aria-current="page"' : '') + '>' + p.label + '</a></li>';
    }).join('');
  }

  function drawerPanel(current, closeTag) {
    return '<div class="drawer-panel">' +
      '<div class="drawer-panel__head"><span class="eyebrow">Navigation</span>' + closeTag + '</div>' +
      '<ul class="drawer-links">' + navLinks(current) + '</ul>' +
      '<div class="lang-switch" role="group" aria-label="Language"><button type="button" aria-pressed="true">EN</button><button type="button" aria-pressed="false">VI</button></div>' +
      '</div>';
  }
  window.ReaderChrome = { drawerPanel: drawerPanel };

  function renderChrome() {
    var current = document.body.getAttribute('data-page') || '';
    var header = document.querySelector('[data-site-header]');
    if (header) {
      header.outerHTML =
        '<a class="skip-link" href="#main">Skip to content</a>' +
        '<header class="site-header"><div class="container site-header__inner">' +
          '<a class="wordmark" href="home.html" aria-label="Đức Trần — home">' + avatar +
            '<span class="wordmark__name">Đức Trần<em>.</em></span></a>' +
          '<nav class="site-nav" aria-label="Primary"><ul>' + navLinks(current) + '</ul></nav>' +
          '<div class="site-actions">' +
            '<button class="icon-btn theme-toggle" type="button" data-theme-toggle aria-label="Switch to dark theme">' + icon.moon + icon.sun + '</button>' +
            '<div class="lang-switch lang-switch--header" role="group" aria-label="Language"><button type="button" aria-pressed="true">EN</button><button type="button" aria-pressed="false">VI</button></div>' +
            '<button class="menu-button" type="button" data-drawer-open aria-haspopup="dialog" aria-controls="site-drawer">' + icon.menu + '<span class="menu-label">Menu</span></button>' +
          '</div>' +
        '</div></header>' +
        '<dialog class="drawer" id="site-drawer" aria-label="Navigation">' +
          drawerPanel(current, '<button class="drawer-close" type="button" data-drawer-close>Close</button>') +
        '</dialog>';
    }
    var footer = document.querySelector('[data-site-footer]');
    if (footer) {
      footer.outerHTML =
        '<footer class="site-footer"><div class="container">' +
          '<div class="site-footer__grid">' +
            '<div><div class="footer-brand">Duc Tran<em>.</em></div><p>A quiet notebook for software, systems, and the work around them.</p></div>' +
            '<nav aria-label="Footer"><h2>Navigate</h2><ul>' + navLinks(current) + '</ul></nav>' +
            '<div><h2>Elsewhere</h2><p style="margin-top:0">Verified contact links will appear here when the author profile is published.</p></div>' +
          '</div>' +
          '<div class="site-footer__bar">© 2026 Duc Tran.</div>' +
        '</div></footer>';
    }
  }

  function syncThemeButtons() {
    var dark = root.getAttribute('data-theme') === 'dark';
    document.querySelectorAll('[data-theme-toggle]').forEach(function (b) {
      b.setAttribute('aria-label', dark ? 'Switch to light theme' : 'Switch to dark theme');
      b.setAttribute('aria-pressed', String(dark));
    });
  }

  function init() {
    renderChrome();
    syncThemeButtons();

    document.addEventListener('click', function (e) {
      var t = e.target;
      var toggle = t.closest('[data-theme-toggle]');
      if (toggle) {
        var next = root.getAttribute('data-theme') === 'dark' ? 'light' : 'dark';
        root.setAttribute('data-theme', next);
        try { localStorage.setItem('reader-theme', next); } catch (err) { /* ignore */ }
        syncThemeButtons();
        return;
      }
      var lang = t.closest('.lang-switch button');
      if (lang) {
        // Visual only: every switch on the page mirrors the chosen label.
        var label = lang.textContent;
        document.querySelectorAll('.lang-switch button').forEach(function (b) {
          b.setAttribute('aria-pressed', String(b.textContent === label));
        });
        return;
      }
      var drawer = document.getElementById('site-drawer');
      if (t.closest('[data-drawer-open]') && drawer) { drawer.showModal(); return; }
      if (t.closest('[data-drawer-close]') && drawer) { drawer.close(); return; }
      if (drawer && t === drawer) { drawer.close(); return; } // backdrop click

      var copy = t.closest('[data-copy-link]');
      if (copy) {
        var status = document.querySelector('[data-copy-status]');
        var done = function () { if (status) { status.hidden = false; setTimeout(function () { status.hidden = true; }, 2400); } };
        if (navigator.clipboard && navigator.clipboard.writeText) {
          navigator.clipboard.writeText(location.href).then(done, done);
        } else { done(); }
        return;
      }
      var retry = t.closest('[data-retry]');
      if (retry) {
        var box = retry.closest('[data-retry-box]');
        var err = box && box.querySelector('[data-state-error]');
        var load = box && box.querySelector('[data-state-loading]');
        if (err && load) {
          err.hidden = true; load.hidden = false;
          setTimeout(function () { load.hidden = true; err.hidden = false; retry.focus(); }, 1200);
        }
      }
    });

    // Close the drawer automatically if the viewport grows past the mobile breakpoint.
    window.matchMedia('(min-width: 801px)').addEventListener('change', function (m) {
      var d = document.getElementById('site-drawer');
      if (m.matches && d && d.open) d.close();
    });
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init);
  else init();
})();
