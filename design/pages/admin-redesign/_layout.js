/* My-CMS admin REDESIGN — shared AdminLayout (refined copy of ../admin/_layout.js).
   Redesigned pages: users, backup, authorization, mcp-connect. Other menu items link to the current ../admin/ pages.
   Side panels: <dialog class="sheet"> opened with data-open / showModal (native focus trap + Esc).
   Load synchronously in <head>:  <script src="_layout.js"></script>
   Page body contract:
     <main data-page="categories" data-crumbs="Categories|categories.html > Create Category"> … </main>
     <body data-layout="none"> skips the admin chrome (login, auth callback, gallery).
   Helpers (global): icon(name, cls), toast(msg, type), confirmDelete(kind, name, onConfirm)
   Declarative hooks: [data-icon], [data-open=dialogId], [data-close], [data-toast], [data-delete][data-name], [data-fab] */
(function () {
  // ---------- theme (runs before paint) ----------
  var KEY = 'mycms-theme', mem = null;
  function getTheme() { try { return localStorage.getItem(KEY) || mem; } catch (e) { return mem; } }
  function setTheme(t) { mem = t; try { localStorage.setItem(KEY, t); } catch (e) {} document.documentElement.setAttribute('data-theme', t); }
  document.documentElement.setAttribute('data-theme', getTheme() === 'dark' ? 'dark' : 'emerald');

  // ---------- head assets ----------
  document.write(
    '<link rel="preconnect" href="https://fonts.googleapis.com"><link rel="preconnect" href="https://fonts.gstatic.com" crossorigin>' +
    '<link href="https://fonts.googleapis.com/css2?family=Roboto:wght@400;500;700&family=Roboto+Mono:wght@400;500&display=swap" rel="stylesheet">' +
    '<link href="https://cdn.jsdelivr.net/npm/daisyui@5" rel="stylesheet" type="text/css">' +
    '<link href="https://cdn.jsdelivr.net/npm/daisyui@5/themes.css" rel="stylesheet" type="text/css">' +
    '<script src="https://cdn.jsdelivr.net/npm/@tailwindcss/browser@4"><\/script>' +
    '<style>' +
    '/* OD-LAYOUT-PRIMITIVES v1 (subset) */' +
    '@layer od-layout{[hidden]:not([hidden="until-found" i]){display:none!important}dialog:not([open]){display:none!important}' +
    '.od-icon{display:inline-block;inline-size:var(--od-icon-size,1em);block-size:var(--od-icon-size,1em);flex:none}' +
    '.od-truncate{display:block;max-width:100%;overflow:hidden;white-space:nowrap;text-overflow:ellipsis}' +
    '.od-nowrap{white-space:nowrap}}' +
    ':root [hidden]:where(:not([hidden="until-found" i])){display:none}' +
    '/* /OD-LAYOUT-PRIMITIVES v1 */' +
    'html,body{font-family:"Roboto",Inter,Avenir,Helvetica,Arial,sans-serif}' +
    '.font-mono,code,kbd,pre{font-family:"Roboto Mono",ui-monospace,SFMono-Regular,Menlo,monospace}' +
    '.fab-wrap{position:fixed;right:1.5rem;bottom:1.5rem;z-index:30;display:flex;flex-direction:column-reverse;align-items:center;gap:.75rem}' +
    '.fab-wrap .fab-main .od-icon{transition:transform .2s ease-out}.fab-wrap.is-open .fab-main .od-icon{transform:rotate(45deg)}' +
    '.fab-wrap .fab-item{transition:opacity .15s ease-out,transform .15s ease-out}.fab-wrap:not(.is-open) .fab-item{opacity:0;transform:translateY(.5rem);pointer-events:none}' +
    '.sonner{position:fixed;right:1.5rem;bottom:1.5rem;z-index:60;display:flex;flex-direction:column;gap:.5rem;width:min(356px,calc(100vw - 3rem))}' +
    '.sonner>div{animation:toast-in .2s ease-out}@keyframes toast-in{from{opacity:0;transform:translateY(.5rem)}}' +
    'dialog.sheet{margin:0 0 0 auto;padding:0;border:0;height:100dvh;max-height:100dvh;width:min(520px,100vw);max-width:100vw;box-shadow:0 0 40px color-mix(in oklch,var(--color-base-content) 20%,transparent)}' +
    'dialog.sheet[open]{display:flex;flex-direction:column;animation:sheet-in .25s ease-out}dialog.sheet::backdrop{background:color-mix(in oklch,var(--color-neutral) 45%,transparent)}@keyframes sheet-in{from{transform:translateX(24px);opacity:0}}' +
    ':where(a,button,input,select,textarea,summary,[tabindex]):focus-visible{outline:2px solid var(--color-primary);outline-offset:2px}' +
    '@media (prefers-reduced-motion:reduce){*,*::before,*::after{animation-duration:.01ms!important;transition-duration:.01ms!important}}' +
    '</style>'
  );

  // ---------- lucide icons (24×24, stroke 2) ----------
  var I = {
    'menu': '<line x1="4" x2="20" y1="12" y2="12"/><line x1="4" x2="20" y1="6" y2="6"/><line x1="4" x2="20" y1="18" y2="18"/>',
    'sun': '<circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/>',
    'moon': '<path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/>',
    'search': '<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>',
    'bug': '<path d="m8 2 1.88 1.88"/><path d="M14.12 3.88 16 2"/><path d="M9 7.13v-1a3.003 3.003 0 1 1 6 0v1"/><path d="M12 20c-3.3 0-6-2.7-6-6v-3a4 4 0 0 1 4-4h4a4 4 0 0 1 4 4v3c0 3.3-2.7 6-6 6"/><path d="M12 20v-9"/><path d="M6.53 9C4.6 8.8 3 7.1 3 5"/><path d="M6 13H2"/><path d="M3 21c0-2.1 1.7-3.9 3.8-4"/><path d="M20.97 5c0 2.1-1.6 3.8-3.5 4"/><path d="M22 13h-4"/><path d="M17.2 17c2.1.1 3.8 1.9 3.8 4"/>',
    'log-out': '<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><polyline points="16 17 21 12 16 7"/><line x1="21" x2="9" y1="12" y2="12"/>',
    'home': '<path d="m3 9 9-7 9 7v11a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><polyline points="9 22 9 12 15 12 15 22"/>',
    'user-circle': '<circle cx="12" cy="12" r="10"/><circle cx="12" cy="10" r="3"/><path d="M7 20.662V19a2 2 0 0 1 2-2h6a2 2 0 0 1 2 2v1.662"/>',
    'user': '<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>',
    'users': '<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/>',
    'layout-dashboard': '<rect width="7" height="9" x="3" y="3" rx="1"/><rect width="7" height="5" x="14" y="3" rx="1"/><rect width="7" height="9" x="14" y="12" rx="1"/><rect width="7" height="5" x="3" y="16" rx="1"/>',
    'layout-grid': '<rect width="7" height="7" x="3" y="3" rx="1"/><rect width="7" height="7" x="14" y="3" rx="1"/><rect width="7" height="7" x="14" y="14" rx="1"/><rect width="7" height="7" x="3" y="14" rx="1"/>',
    'folder': '<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>',
    'file': '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/>',
    'file-text': '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M10 9H8"/><path d="M16 13H8"/><path d="M16 17H8"/>',
    'file-spreadsheet': '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M8 13h2"/><path d="M14 13h2"/><path d="M8 17h2"/><path d="M14 17h2"/>',
    'image': '<rect width="18" height="18" x="3" y="3" rx="2" ry="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21"/>',
    'code': '<polyline points="16 18 22 12 16 6"/><polyline points="8 6 2 12 8 18"/>',
    'database': '<ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5V19A9 3 0 0 0 21 19V5"/><path d="M3 12A9 3 0 0 0 21 12"/>',
    'database-backup': '<ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 12a9 3 0 0 0 5 2.69"/><path d="M21 9.3V5"/><path d="M3 5v14a9 3 0 0 0 6.47 2.88"/><path d="M12 12v4h4"/><path d="M13 20a5 5 0 0 0 9-3 4.5 4.5 0 0 0-4.5-4.5c-1.33 0-2.54.54-3.41 1.41L12 16"/>',
    'archive-restore': '<rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h2"/><path d="M20 8v11a2 2 0 0 1-2 2h-2"/><path d="m9 15 3-3 3 3"/><path d="M12 12v9"/>',
    'list-checks': '<path d="m3 17 2 2 4-4"/><path d="m3 7 2 2 4-4"/><path d="M13 6h8"/><path d="M13 12h8"/><path d="M13 18h8"/>',
    'shield': '<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/>',
    'shield-check': '<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/>',
    'shield-alert': '<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="M12 8v4"/><path d="M12 16h.01"/>',
    'plug': '<path d="M12 22v-5"/><path d="M9 8V2"/><path d="M15 8V2"/><path d="M18 8v5a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V8Z"/>',
    'key-round': '<path d="M2.586 17.414A2 2 0 0 0 2 18.828V21a1 1 0 0 0 1 1h3a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h1a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h.172a2 2 0 0 0 1.414-.586l.814-.814a6.5 6.5 0 1 0-4-4z"/><circle cx="16.5" cy="7.5" r=".5" fill="currentColor"/>',
    'lock': '<rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
    'mail': '<rect width="20" height="16" x="2" y="4" rx="2"/><path d="m22 7-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 7"/>',
    'phone': '<path d="M22 16.92v3a2 2 0 0 1-2.18 2 19.79 19.79 0 0 1-8.63-3.07 19.5 19.5 0 0 1-6-6 19.79 19.79 0 0 1-3.07-8.67A2 2 0 0 1 4.11 2h3a2 2 0 0 1 2 1.72 12.84 12.84 0 0 0 .7 2.81 2 2 0 0 1-.45 2.11L8.09 9.91a16 16 0 0 0 6 6l1.27-1.27a2 2 0 0 1 2.11-.45 12.84 12.84 0 0 0 2.81.7A2 2 0 0 1 22 16.92z"/>',
    'plus': '<path d="M5 12h14"/><path d="M12 5v14"/>',
    'pencil': '<path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/><path d="m15 5 4 4"/>',
    'trash': '<path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/>',
    'x': '<path d="M18 6 6 18"/><path d="m6 6 12 12"/>',
    'check': '<path d="M20 6 9 17l-5-5"/>',
    'chevron-down': '<path d="m6 9 6 6 6-6"/>',
    'chevron-up': '<path d="m18 15-6-6-6 6"/>',
    'chevron-right': '<path d="m9 18 6-6-6-6"/>',
    'chevrons-up-down': '<path d="m7 15 5 5 5-5"/><path d="m7 9 5-5 5 5"/>',
    'arrow-left': '<path d="m12 19-7-7 7-7"/><path d="M19 12H5"/>',
    'filter': '<polygon points="22 3 2 3 10 12.46 10 19 14 21 14 12.46 22 3"/>',
    'check-circle': '<path d="M22 11.08V12a10 10 0 1 1-5.93-9.14"/><path d="m9 11 3 3L22 4"/>',
    'x-circle': '<circle cx="12" cy="12" r="10"/><path d="m15 9-6 6"/><path d="m9 9 6 6"/>',
    'alert-circle': '<circle cx="12" cy="12" r="10"/><line x1="12" x2="12" y1="8" y2="12"/><line x1="12" x2="12.01" y1="16" y2="16"/>',
    'alert-triangle': '<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>',
    'info': '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>',
    'save': '<path d="M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z"/><path d="M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7"/><path d="M7 3v4a1 1 0 0 0 1 1h7"/>',
    'tag': '<path d="M12.586 2.586A2 2 0 0 0 11.172 2H4a2 2 0 0 0-2 2v7.172a2 2 0 0 0 .586 1.414l8.704 8.704a2.426 2.426 0 0 0 3.42 0l6.58-6.58a2.426 2.426 0 0 0 0-3.42z"/><circle cx="7.5" cy="7.5" r=".5" fill="currentColor"/>',
    'globe': '<circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/>',
    'sparkles': '<path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/><path d="M20 3v4"/><path d="M22 5h-4"/><path d="M4 17v2"/><path d="M5 18H3"/>',
    'refresh': '<path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/>',
    'copy': '<rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>',
    'eye': '<path d="M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0"/><circle cx="12" cy="12" r="3"/>',
    'upload': '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="17 8 12 3 7 8"/><line x1="12" x2="12" y1="3" y2="15"/>',
    'download': '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" x2="12" y1="15" y2="3"/>',
    'external-link': '<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>',
    'link': '<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>',
    'clock': '<circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/>',
    'wifi-off': '<path d="M12 20h.01"/><path d="M8.5 16.429a5 5 0 0 1 7 0"/><path d="M5 12.859a10 10 0 0 1 5.17-2.69"/><path d="M19 12.859a10 10 0 0 0-2.007-1.523"/><path d="M2 8.82a15 15 0 0 1 4.177-2.643"/><path d="M22 8.82a15 15 0 0 0-11.288-3.764"/><path d="m2 2 20 20"/>',
    'inbox': '<polyline points="22 12 16 12 14 15 10 15 8 12 2 12"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/>',
    'terminal': '<polyline points="4 17 10 11 4 5"/><line x1="12" x2="20" y1="19" y2="19"/>',
    'bold': '<path d="M6 12h9a4 4 0 0 1 0 8H7a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1h7a4 4 0 0 1 0 8"/>',
    'italic': '<line x1="19" x2="10" y1="4" y2="4"/><line x1="14" x2="5" y1="20" y2="20"/><line x1="15" x2="9" y1="4" y2="20"/>',
    'underline': '<path d="M6 4v6a6 6 0 0 0 12 0V4"/><line x1="4" x2="20" y1="20" y2="20"/>',
    'strikethrough': '<path d="M16 4H9a3 3 0 0 0-2.83 4"/><path d="M14 12a4 4 0 0 1 0 8H6"/><line x1="4" x2="20" y1="12" y2="12"/>',
    'heading-2': '<path d="M4 12h8"/><path d="M4 18V6"/><path d="M12 18V6"/><path d="M21 18h-4c0-4 4-3 4-6 0-1.5-2-2.5-4-1"/>',
    'list': '<path d="M3 12h.01"/><path d="M3 18h.01"/><path d="M3 6h.01"/><path d="M8 12h13"/><path d="M8 18h13"/><path d="M8 6h13"/>',
    'list-ordered': '<path d="M10 12h11"/><path d="M10 18h11"/><path d="M10 6h11"/><path d="M4 10h2"/><path d="M4 6h1v4"/><path d="M6 18H4c0-1 2-2 2-3s-1-1.5-2-1"/>',
    'quote': '<path d="M16 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z"/><path d="M5 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z"/>',
    'undo': '<path d="M9 14 4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5a5.5 5.5 0 0 1-5.5 5.5H11"/>',
    'user-plus': '<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><line x1="19" x2="19" y1="8" y2="14"/><line x1="22" x2="16" y1="11" y2="11"/>',
    'ban': '<circle cx="12" cy="12" r="10"/><path d="m4.9 4.9 14.2 14.2"/>',
    'rotate-ccw': '<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/>',
    'history': '<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/>',
    'server': '<rect width="20" height="8" x="2" y="2" rx="2" ry="2"/><rect width="20" height="8" x="2" y="14" rx="2" ry="2"/><line x1="6" x2="6.01" y1="6" y2="6"/><line x1="6" x2="6.01" y1="18" y2="18"/>',
    'activity': '<path d="M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2"/>',
    'arrow-right': '<path d="M5 12h14"/><path d="m12 5 7 7-7 7"/>',
    'chevron-left': '<path d="m15 18-6-6 6-6"/>',
    'circle': '<circle cx="12" cy="12" r="10"/>',
    'more-horizontal': '<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>',
    'eye-off': '<path d="M10.733 5.076a10.744 10.744 0 0 1 11.205 6.575 1 1 0 0 1 0 .696 10.747 10.747 0 0 1-1.444 2.49"/><path d="M14.084 14.158a3 3 0 0 1-4.242-4.242"/><path d="M17.479 17.499a10.75 10.75 0 0 1-15.417-5.151 1 1 0 0 1 0-.696 10.75 10.75 0 0 1 4.446-5.143"/><path d="m2 2 20 20"/>',
    'redo': '<path d="m15 14 5-5-5-5"/><path d="M20 9H9.5A5.5 5.5 0 0 0 4 14.5A5.5 5.5 0 0 0 9.5 20H13"/>'
  };
  window.ICONS = I;
  window.icon = function (name, cls) {
    var body = I[name];
    if (!body) { console.warn('missing icon', name); body = '<circle cx="12" cy="12" r="9"/>'; }
    return '<svg class="od-icon ' + (cls || 'size-4') + '" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' + body + '</svg>';
  };
  function hydrateIcons(root) {
    root.querySelectorAll('[data-icon]').forEach(function (el) {
      var tpl = document.createElement('template');
      tpl.innerHTML = icon(el.getAttribute('data-icon'), el.getAttribute('class') || 'size-4');
      el.replaceWith(tpl.content.firstChild);
    });
  }
  window.hydrateIcons = hydrateIcons;

  // ---------- toast (sonner style) ----------
  var TOAST_ICON = { success: ['check-circle', 'text-success'], error: ['x-circle', 'text-error'], info: ['info', 'text-info'], warning: ['alert-triangle', 'text-warning'] };
  window.toast = function (msg, type) {
    type = type || 'success';
    var host = document.querySelector('.sonner');
    if (!host) { host = document.createElement('section'); host.className = 'sonner'; host.setAttribute('aria-live', 'polite'); document.body.appendChild(host); }
    var t = TOAST_ICON[type] || TOAST_ICON.info;
    var el = document.createElement('div');
    el.className = 'flex items-center gap-3 rounded-box border border-base-300 bg-base-100 text-base-content shadow-lg px-4 py-3 text-sm';
    el.innerHTML = icon(t[0], 'size-5 ' + t[1]) + '<span class="flex-1"></span>';
    el.querySelector('span').textContent = msg;
    host.appendChild(el);
    if (type !== 'error') setTimeout(function () { el.remove(); }, 4000);
    else { var x = document.createElement('button'); x.className = 'btn btn-ghost btn-xs btn-circle'; x.setAttribute('aria-label', 'Dismiss'); x.innerHTML = icon('x', 'size-3'); x.onclick = function () { el.remove(); }; el.appendChild(x); }
  };

  // ---------- shared delete confirm ----------
  var pendingDelete = null;
  window.confirmDelete = function (kind, name, onConfirm, opener) {
    var d = document.getElementById('dlg-confirm-delete');
    if (!d) {
      d = document.createElement('dialog');
      d.id = 'dlg-confirm-delete'; d.className = 'modal';
      d.innerHTML = '<div class="modal-box"><h3 class="font-bold text-lg">Confirm Deletion</h3><p class="py-4">Are you sure you want to delete the <span data-kind></span> "<span data-name class="font-semibold"></span>"? This action cannot be undone.</p>' +
        '<div class="modal-action"><button type="button" class="btn btn-ghost" data-close>Cancel</button><button type="button" class="btn btn-error" data-confirm>Delete</button></div></div><form method="dialog" class="modal-backdrop"><button>close</button></form>';
      document.body.appendChild(d);
      d.querySelector('[data-confirm]').addEventListener('click', function () { var p = pendingDelete; pendingDelete = null; d.close(); if (p) p(); });
    }
    d.querySelector('[data-kind]').textContent = kind;
    d.querySelector('[data-name]').textContent = name;
    pendingDelete = onConfirm;
    d.addEventListener('close', function once() { d.removeEventListener('close', once); if (opener && opener.isConnected) opener.focus(); else { var p = document.querySelector('main .btn-primary'); if (p) p.focus(); } });
    d.showModal();
  };

  // ---------- admin chrome ----------
  var NAV = [
    { key: 'dashboard', label: 'Dashboard', href: '../admin/dashboard.html', icon: 'layout-dashboard' },
    { group: 'Resources', items: [
      { key: 'categories', label: 'Categories', href: '../admin/categories.html', icon: 'folder' },
      { key: 'blogs', label: 'Blogs', href: '../admin/blogs.html', icon: 'file-text' },
      { key: 'media', label: 'Media', href: '../admin/media.html', icon: 'image' }
    ] },
    { group: 'Administration', items: [
      { key: 'users', label: 'Users', href: 'users.html', icon: 'users' },
      { key: 'seo', label: 'SEO head assets', href: '../admin/seo-head-assets.html', icon: 'code' },
      { key: 'backup', label: 'Backup', href: 'backup.html', icon: 'database-backup' },
      { key: 'authorization', label: 'Authorization', href: 'authorization.html', icon: 'shield-check' },
      { key: 'mcp', label: 'MCP connect', href: 'mcp-connect.html', icon: 'plug' }
    ] }
  ];
  function navItem(it, active) {
    return '<li><a href="' + it.href + '"' + (it.key === active ? ' class="menu-active" aria-current="page"' : '') + '>' + icon(it.icon, 'size-4') + it.label + '</a></li>';
  }
  function crumbs(spec) {
    if (!spec) return '';
    var html = '<div class="breadcrumbs text-sm"><ul><li><a href="../admin/dashboard.html" class="hover:text-primary gap-1">' + icon('home', 'size-4') + 'Admin</a></li>';
    var parts = spec.split('>').map(function (s) { return s.trim(); });
    parts.forEach(function (p, i) {
      var seg = p.split('|');
      if (seg[1] && i < parts.length - 1) html += '<li><a href="' + seg[1] + '" class="hover:text-primary">' + seg[0] + '</a></li>';
      else html += '<li><span class="opacity-70"' + (i === parts.length - 1 ? ' aria-current="page"' : '') + '>' + seg[0] + '</span></li>';
    });
    return html + '</ul></div>';
  }
  function themeIcon() { return document.documentElement.getAttribute('data-theme') === 'dark' ? icon('sun', 'size-5') : icon('moon', 'size-5'); }

  function buildChrome() {
    var main = document.querySelector('main');
    if (!main) return;
    var active = main.getAttribute('data-page');
    var nav = NAV.map(function (n) {
      if (!n.group) return navItem(n, active);
      return '<li><details open><summary>' + n.group + '</summary><ul>' + n.items.map(function (i) { return navItem(i, active); }).join('') + '</ul></details></li>';
    }).join('');
    var wrap = document.createElement('div');
    wrap.className = 'drawer lg:drawer-open';
    wrap.innerHTML =
      '<input id="admin-drawer" type="checkbox" class="drawer-toggle">' +
      '<div class="drawer-content flex flex-col min-h-screen bg-base-200/60">' +
        '<header class="navbar sticky top-0 z-30 bg-base-100 border-b border-base-300 px-4 lg:px-6 gap-2 min-h-14 py-1">' +
          '<div class="flex-none flex items-center gap-1">' +
            '<label for="admin-drawer" class="btn btn-ghost btn-circle lg:hidden" aria-label="Open menu">' + icon('menu', 'size-5') + '</label>' +
            '<button type="button" class="btn btn-ghost btn-circle" id="theme-toggle" aria-label="Toggle theme">' + themeIcon() + '</button>' +
          '</div>' +
          '<div class="flex-1"></div>' +
          '<div class="flex-none flex items-center gap-2">' +
            '<label class="hidden md:flex items-center gap-1"><span class="sr-only">Search</span><input type="search" placeholder="Search..." class="input input-sm w-36 focus:w-64 transition-[width] duration-200"><button type="button" class="btn btn-ghost btn-circle btn-sm" aria-label="Search">' + icon('search', 'size-4') + '</button></label>' +
            '<div class="dropdown dropdown-end">' +
              '<div tabindex="0" role="button" class="btn btn-ghost btn-sm">' + icon('bug', 'size-4 text-warning') + 'Debug</div>' +
              '<ul tabindex="0" class="dropdown-content menu bg-base-100 rounded-box z-50 w-56 p-2 shadow-lg border border-base-300">' +
                '<li class="menu-title">Supabase Debug</li>' +
                ['Check Auth', 'Show Token', 'Refresh Token', 'User Info', 'Check Validity', 'Load User'].map(function (x) { return '<li><button type="button" data-toast="' + x + ': OK (mock)" data-toast-type="info">' + x + '</button></li>'; }).join('') +
                '<div class="divider my-1"></div><li><button type="button" class="text-accent" data-toast="Full state logged to console" data-toast-type="info">Full State (Console)</button></li>' +
              '</ul></div>' +
            '<a href="../admin/login.html" class="btn btn-error btn-sm">' + icon('log-out', 'size-4') + 'Logout</a>' +
          '</div>' +
        '</header>' +
                '<div class="px-4 lg:px-8 py-6 flex flex-col gap-6 flex-1 w-full max-w-7xl mx-auto" id="admin-content">' + crumbs(main.getAttribute('data-crumbs')) + '</div>' +
      '</div>' +
      '<div class="drawer-side z-40">' +
        '<label for="admin-drawer" aria-label="Close menu" class="drawer-overlay"></label>' +
        '<aside class="w-64 min-h-full bg-base-200 border-r border-base-300 flex flex-col">' +
          '<div class="flex items-center gap-3 p-4">' +
            '<div class="avatar avatar-placeholder"><div class="w-12 rounded-full bg-base-300 text-base-content/70">' + icon('user-circle', 'size-8') + '</div></div>' +
            '<div class="min-w-0"><div class="font-bold od-truncate">Admin User</div><div class="text-sm text-base-content/60 od-truncate">admin@example.com</div></div>' +
          '</div>' +
          '<ul class="menu w-full px-2 pb-4">' + nav + '</ul>' +
        '</aside>' +
      '</div>';
    main.parentNode.insertBefore(wrap, main);
    wrap.querySelector('#admin-content').appendChild(main);
    document.getElementById('theme-toggle').addEventListener('click', function () {
      setTheme(document.documentElement.getAttribute('data-theme') === 'dark' ? 'emerald' : 'dark');
      this.innerHTML = themeIcon();
    });
  }

  // ---------- floating save/cancel ----------
  function buildFab(host) {
    var cancelHref = host.getAttribute('data-cancel') || 'dashboard.html';
    var saved = host.getAttribute('data-saved') || 'Saved successfully';
    host.className = 'fab-wrap';
    host.innerHTML =
      '<button type="button" class="btn btn-lg btn-circle btn-primary shadow-lg fab-main" aria-label="Show save and cancel" aria-expanded="false">' + icon('plus', 'size-6') + '</button>' +
      '<button type="button" class="btn btn-circle btn-success shadow-lg fab-item" aria-label="Save" data-fab-save>' + icon('save', 'size-5') + '</button>' +
      '<a href="' + cancelHref + '" class="btn btn-circle bg-base-100 border-base-300 shadow-lg fab-item" aria-label="Cancel">' + icon('x', 'size-5') + '</a>';
    var mainBtn = host.querySelector('.fab-main');
    mainBtn.addEventListener('click', function () {
      var open = host.classList.toggle('is-open');
      mainBtn.setAttribute('aria-expanded', String(open));
    });
    host.querySelector('[data-fab-save]').addEventListener('click', function () {
      var b = this; b.innerHTML = '<span class="loading loading-spinner loading-sm"></span>'; b.disabled = true;
      setTimeout(function () { b.innerHTML = icon('save', 'size-5'); b.disabled = false; host.classList.remove('is-open'); mainBtn.setAttribute('aria-expanded', 'false'); mainBtn.focus(); toast(saved); }, 700);
    });
    document.body.classList.add('pb-24');
  }

  // ---------- global delegation ----------
  document.addEventListener('click', function (e) {
    var t = e.target.closest('[data-open]');
    if (t) { var d = document.getElementById(t.getAttribute('data-open')); if (d) { d._opener = t; d.showModal(); } return; }
    t = e.target.closest('[data-close]');
    if (t) { var dl = t.closest('dialog'); if (dl) dl.close(); }
    t = e.target.closest('[data-delete]');
    if (t && !t.disabled) {
      var row = t.closest('[data-row]') || t.closest('tr');
      confirmDelete(t.getAttribute('data-delete'), t.getAttribute('data-name') || '', function () {
        if (row) row.remove();
        var k = t.getAttribute('data-delete');
        toast(k.charAt(0).toUpperCase() + k.slice(1) + ' deleted');
        document.dispatchEvent(new CustomEvent('row-deleted'));
      }, t);
      return;
    }
    t = e.target.closest('[data-toast]');
    if (t) toast(t.getAttribute('data-toast'), t.getAttribute('data-toast-type') || 'success');
  });
  // return focus to the opener when any dialog closes
  document.addEventListener('close', function (e) { var d = e.target; if (d.tagName === 'DIALOG' && d._opener && d._opener.isConnected) d._opener.focus(); }, true);

  document.addEventListener('DOMContentLoaded', function () {
    if (document.body.getAttribute('data-layout') !== 'none') buildChrome();
    document.querySelectorAll('[data-fab]').forEach(buildFab);
    hydrateIcons(document);
  });
})();
