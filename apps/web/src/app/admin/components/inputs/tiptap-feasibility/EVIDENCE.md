# TipTap plain/Vim feasibility spike — evidence

Scope: bounded feasibility spike/prototype only (spec R1/AC1, plan steps 1–3). Nothing here is
wired into production forms, editors, API, persistence, providers, credentials, or autocomplete.

- Repository: `my-cms`, branch `aidlc/define-ai-autocomplete-behavior-and-prov`, base commit
  `56d3cfaa1bcbd7ac8e52649ab87b57a52a80b722`.
- Environment: Node v24.24.0, pnpm 12.29.0, Linux (WSL2), Chromium via Playwright 1.66.1.

## 1. Baseline (verified on the approved base commit)

### Repository facts that differ from spec/plan wording

- `apps/web/src/app/admin/components/inputs/rich-text-editor/` **does not exist** at the base commit.
  `tiptap-editor.tsx` and `rich-text-editor-wrapper.tsx` are also absent. Git history shows those
  files in the parent of `56d3cfa` and commit `56d3cfa` ("Vim-style Markdown editor with Mermaid,
  HTML and image paste (#87)") removed them. The old `tiptap-editor.tsx` used TipTap 3.35.2 ranges
  and had no Vim integration.
- `apps/web/package.json` at base has **no** `@tiptap/*` or `prosemirror-*` dependency. Its editor
  dependencies are CodeMirror (`@codemirror/*`) and `@replit/codemirror-vim` `^6.4.0` (lockfile
  resolved `6.4.0`), plus `@codemirror/view` `6.44.3`.
- Some docs still mention TipTap from the removed editor (`README.md`, `docs/README.md`,
  `docs/features/editor-prose-contract.md`, `packages/editor-prose/README.md` calls it the "former
  TipTap editor", `apps/web/design/my-cms-style-guide.html`). These are stale relative to the base
  commit, not evidence of a current TipTap integration.

### Current editor and mode/keybinding evidence (CodeMirror context only)

- `apps/web/src/app/admin/components/inputs/markdown-editor/markdown-editor.tsx` mounts CodeMirror
  `EditorView`; `editor-setup.ts` holds CodeMirror keymaps; `vim-preference.ts` stores the per-browser
  "Vim keys" choice (default on); `@replit/codemirror-vim` is reconfigured through a `Compartment`.
  Status uses `role="status" aria-label="Editor mode"` showing `PLAIN TEXT` or Vim mode; Escape
  stops propagation while Vim is active so it does not close surrounding UI.
- Existing tests: `markdown-editor.test.tsx` (jsdom), `markdown-editor.browser.test.tsx`
  (Vitest browser + Playwright, real key presses), `blog-form.browser.test.tsx` (plain/Vim toggling
  for article and translation bodies).
- This CodeMirror/Vim implementation is **not** evidence for TipTap-backed plain or Vim modes or
  for the three shortcuts.

### Article/translation body callsites and title/summary scope

- `apps/web/src/app/admin/blogs/blog-form.tsx` imports `ArticleBodyField` from
  `./article-body-field`; `article-body-field.tsx` renders `MarkdownEditor`.
  - Main article body: `ArticleBodyField` with `id="content-editor"`, `label="Full article content"`,
    `subject="article"` (around line 644).
  - Translation body: `ArticleBodyField` with `id={\`translation-content-editor-${field.fieldKey}\`}`,
    `label={\`Content of translation #${index + 1}\`}`, `subject="translation"` (around line 833).
  - Title is a plain `<input {...register('title')}>` (line ~445) and translated title is a plain
    input (line ~790); the summary-equivalent field is "Preview Content" (`previewContent`), plain
    `<textarea>` (line ~611) and translated preview `<textarea>` (line ~812). None of those use an
    editor component.

### Test harness and test seams

- `apps/web/package.json` scripts: `test` = `vitest run`; `test:browser` = `vitest run --config
  vitest.browser.config.ts`; `typecheck` = `tsc --noEmit && tsc --noEmit -p tsconfig.browser.json`;
  `lint` = `eslint .`; `build` = `rsbuild build`.
- `vitest.config.ts`: jsdom, globals, setup `src/test/setup.ts`, excludes `**/*.browser.test.tsx`.
- `vitest.browser.config.ts`: includes `src/**/*.browser.test.tsx`, headless Chromium through
  `@vitest/browser-playwright` 5.1.2, setup `@testing-library/jest-dom/vitest`.
- CI (`ci-my-cms.yml`) runs `pnpm test:coverage` and, for `apps/web` (`browser: true`), installs
  Chromium and runs `pnpm test:browser`.
- Versions observed at base: React 19.3.1, TypeScript ~6.0.3, Vitest 5.1.2,
  `@vitest/browser-playwright` 5.1.2, Playwright 1.66.1.

### Explicit unknowns before the prototype

- No TipTap dependency or editor exists at the approved base; no TipTap Vim integration exists in
  the repository or as an official TipTap package (`@tiptap/extension-vim`, `prosemirror-vim`,
  `tiptap-vim` are absent from npm; community packages `vim-prose` 0.3.1 and `vim-prosemirror`
  0.2.1 exist).
- No executable evidence for plain/Vim shortcut compatibility, modifier handling, or prevention of
  conflicting TipTap/ProseMirror/Vim/browser behavior.

## 2. Prototype and dependencies (isolated, non-production)

Directory: `apps/web/src/app/admin/components/inputs/tiptap-feasibility/`

- `suggestion-bindings.ts` — exact shortcut classifier (`Ctrl+Alt+Shift+Enter` request,
  `Alt+Enter` accept, unmodified `Escape` dismiss; reject extra/meta modifiers) and
  `handleSuggestionKey`, which intercepts through ProseMirror view prop
  `editorProps.handleKeyDown`.
- `tiptap-suggestion-prototype.tsx` — minimal TipTap React fixture. Plain mode = TipTap + StarterKit;
  Vim mode = TipTap + StarterKit + `VimMode` from `vim-prose/tiptap`. Preview is a sibling element
  outside `EditorContent` (not in the document). Accept inserts the synthetic preview string at the
  current selection via a ProseMirror `insertText` transaction; request/dismiss only invoke
  callbacks; no network/provider/credentials/persistence.
- `tiptap-feasibility.css` — fixture-only layout/theme-token fallbacks; no production stylesheet
  changes.
- `suggestion-bindings.test.ts` — exact-modifier unit tests.
- `tiptap-suggestion-prototype.test.tsx` — jsdom plain-mode tests (Vim module mocked; see constraint).
- `tiptap-suggestion-prototype.browser.test.tsx` — Chromium real-keyboard tests for both modes and
  all three bindings, plus a synthetic-screen render/screenshot test.

### Dependency changes (prototype-only, `devDependencies`)

`apps/web/package.json` and `apps/web/pnpm-lock.yaml` only:

- `@tiptap/core` 3.35.3
- `@tiptap/pm` 3.35.3
- `@tiptap/react` 3.35.3
- `@tiptap/starter-kit` 3.35.3
- `vim-prose` 0.3.1 (MIT, GitHub `Kyle-Shanks/vim-prose`, community package; peer deps
  `prosemirror-model`, `prosemirror-state`, `prosemirror-view`, optional `@tiptap/core`).

Resolved ProseMirror instances (single versions shared by TipTap and `vim-prose`):
`prosemirror-model` 1.26.0, `prosemirror-state` 1.4.4, `prosemirror-view` 1.45.0,
`prosemirror-keymap` 1.2.3.

### Integration and dependency constraints found

- Interception uses ProseMirror's `view.someProp('handleKeyDown', ...)` order: `editorProps.handleKeyDown`
  runs before ProseMirror plugins (including TipTap's keymap and `vim-prose`'s plugin). Returning
  `true` makes ProseMirror call `preventDefault()` and stops later `handleKeyDown` handlers. Verified
  in `prosemirror-view` 1.45.0 source (`someProp` checks `this._props` first) and in browser tests
  (`event.defaultPrevented === true`).
- `vim-prose` 0.3.1 publishes extensionless ESM relative imports (`import ... from './state'`).
  Vitest's jsdom/Node runner externalizes it and fails to load it with `ERR_MODULE_NOT_FOUND`.
  Vitest's browser runner (Vite transform) resolves and runs it. The jsdom prototype test therefore
  mocks `vim-prose/tiptap` and covers plain mode only; real Vim coverage is in Chromium. No Vitest
  config or production file was changed to work around this.
- `vim-prose` was chosen over `vim-prosemirror` 0.2.1 because both have the same packaging pattern,
  while `vim-prose` is the earlier package with more observed usage (npm weekly downloads ~430 vs
  ~26 at time of check). This is a community dependency, not an official TipTap extension; its
  long-term maintenance, security, and production bundling (Rsbuild) remain a human-review decision.
- The prototype exercises StarterKit only. The removed historical editor used a larger TipTap
  extension set (tables, images, code blocks, etc.); interactions with that full set were not
  evaluated because no TipTap editor exists at base. The `pnpm build` for the app succeeds because
  the isolated fixture is not imported by production entry points.

## 3. Six-case gate result

All six mode/binding combinations **PASS** in `tiptap-suggestion-prototype.browser.test.tsx` under
headless Chromium with Playwright-driven real keyboard events (`userEvent.keyboard` from
`vitest/browser`), executed with `act` wrapping to keep React state assertions clean. Every case
asserts the intended callback/result, exact document text and paragraph count (no unintended
insertion or paragraph split), editor/Vim mode where applicable, and `defaultPrevented`.

| Mode | Binding | Browser test outcome | What was verified |
| --- | --- | --- | --- |
| Plain | Ctrl+Alt+Shift+Enter request | PASS | `onRequest` once; accept/dismiss not called; text unchanged; 1 paragraph; mode still `PLAIN`; keydown prevented. |
| Plain | Alt-Enter accept | PASS | `onAccept` once; only preview sentence inserted at selection (`Inserted sentence.alpha beta`); 1 paragraph (no newline/split); mode `PLAIN`; keydown prevented. |
| Plain | Escape dismiss | PASS | `onDismiss` once; accept/request not called; document unchanged; 1 paragraph; mode `PLAIN`; keydown prevented. |
| Vim | Ctrl+Alt+Shift+Enter request | PASS | Starts `VIM NORMAL`; `onRequest` once; accept/dismiss not called; document unchanged; 1 paragraph; stays `VIM NORMAL`; keydown prevented. |
| Vim | Alt-Enter accept | PASS | Entered `VIM INSERT` via `i`; `onAccept` once; only preview sentence inserted; 1 paragraph (no newline/split); still `VIM INSERT` (no Vim command/mode change); keydown prevented. |
| Vim | Escape dismiss | PASS | Entered `VIM INSERT`; `onDismiss` once; document unchanged; stays `VIM INSERT` (Escape did not exit insert while preview was open). After clearing preview, a second Escape moves to `VIM NORMAL` and does not dismiss again, proving Vim's own Escape still works when no preview is shown. |

Additional passing evidence:

- Plain/Vim no-preview negative tests: Alt-Enter without a preview is consumed and changes nothing;
  Escape without a preview keeps Vim's normal behavior.
- Vim integration test: `x` deletes the character under the cursor (`alpha beta` -> `lpha beta`) and
  `i` enters `VIM INSERT`, showing the Vim plugin is active rather than an inert prop.
- `suggestion-bindings.test.ts`: all exact bindings map correctly; 12 near-miss modifier combos
  (Enter, Shift+Enter, Ctrl+Enter, Ctrl+Alt+Enter, Alt+Shift+Enter, Meta combos, Ctrl/Alt/Shift/Meta+Escape,
  Alt+x) are ignored.
- jsdom plain-mode tests (with `vim-prose/tiptap` mocked) pass the same request/accept/dismiss and
  no-preview assertions for plain mode.

### Commands and observed outcomes

Run from `apps/web`:

1. `pnpm install --frozen-lockfile` — passed with the modified lockfile ("Lockfile is up to date").
2. `pnpm vitest run src/app/admin/components/inputs/tiptap-feasibility` — **2 files, 19 tests
   passed** (15 classifier + 4 jsdom plain-mode).
3. `pnpm vitest run --config vitest.browser.config.ts --reporter=verbose src/app/admin/components/inputs/tiptap-feasibility/tiptap-suggestion-prototype.browser.test.tsx`
   — **1 file, 8 tests passed** (the six mode/binding cases, Vim keys, synthetic screen render).
   The six named cases in output:
   - `plain mode > Ctrl+Alt+Shift+Enter requests a suggestion without changing the document or mode`
   - `plain mode > Alt-Enter accepts only the preview sentence, without inserting a newline`
   - `plain mode > Escape dismisses the preview without changing the document`
   - `Vim mode > Ctrl+Alt+Shift+Enter requests a suggestion without running a Vim command or changing text`
   - `Vim mode > Alt-Enter accepts only the preview sentence in insert mode, without a newline or mode change`
   - `Vim mode > Escape dismisses the preview without leaving Vim insert mode, and Escape works again once dismissed`
4. `pnpm typecheck` — passed (`tsc --noEmit && tsc --noEmit -p tsconfig.browser.json`).
5. `pnpm lint` — passed (`eslint .`).
6. `pnpm build` — passed (Rsbuild production build; fixture is not imported by production entry).
7. `pnpm test` — **47 files, 571 tests passed** (full jsdom suite).
8. `pnpm test:browser` — **3 files, 16 tests passed** (full Chromium suite).

### Screenshot evidence

The fixture renders a screen only with synthetic text. Screenshot captured in headless Chromium via
`VITE_TIPTAP_SCREENSHOT_PATH=__screenshots__/tiptap-feasibility.png pnpm vitest run --config
vitest.browser.config.ts src/app/admin/components/inputs/tiptap-feasibility/tiptap-suggestion-prototype.browser.test.tsx`
(writes inside the Vite root), then copied to:

`/repos/hub/.dtech-aidlc/intents/define-ai-autocomplete-behavior-and-prov/proof/tiptap-feasibility.png`

(414x896 PNG). It shows the `VIM NORMAL` status, synthetic draft paragraph, and preview panel
(`Synthetic suggestion preview sentence.` / `Alt-Enter accepts · Escape dismisses`). The generated
`__screenshots__` folder inside the repo was removed.

## 4. Limitations and gate conclusion

What these tests do **not** establish:

- Native OS/browser shortcut ownership: Chromium headless on Linux only. Alt+Enter or
  Ctrl+Alt+Shift+Enter may be reserved or intercepted by Windows/macOS/Linux window managers,
  terminal, desktop environments, or other browsers (Firefox/Safari/Edge), and keyboard layouts
  (AltGr/IME) may alter event fields. Playwright events are trusted browser events but not physical
  keyboards on all platforms.
- jsdom/synthetic events cannot establish browser defaults, real selection/focus behavior, or
  layout; they are supplementary only.
- Full production TipTap extension set (tables, media, code blocks, custom node views) and the real
  admin form integration are untested; the base repository currently has no TipTap editor.
- The prototype's accept path inserts at the current selection; stale-response/selection-validity,
  debounce, consent, provider, credentials, persistence, rate limiting, and UI accessibility
  requirements (R2–R6) are intentionally not implemented.
- Third-party `vim-prose` dependency suitability (maintenance, security review, production bundler
  behavior) is a decision for the human owner, not settled by these tests.

**Gate status:** for the bounded prototype, both TipTap-backed modes and all three bindings have
concrete passing executable browser test evidence; no conflicting TipTap/ProseMirror/Vim/browser
command or unintended document mutation was observed in those cases. This supports feasibility
only. Feature implementation remains blocked/unauthorized until separately permitted; no provider,
configuration, credential, persistence, network, or production autocomplete code was added.
