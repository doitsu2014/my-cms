# My-CMS — Design System

> Documentation of the **existing** design system of My-CMS, a self-hosted CMS. Nothing here is a new brand: every token and component is what the code already ships.
> Visual reference: open [`index.html`](./index.html) (light/dark toggle in the header).

## 1. Direction

My-CMS has **two surfaces with deliberately different personalities**, joined by one shared article-rendering contract.

| Surface | Package | Personality | Built with |
|---|---|---|---|
| **A. Admin app** | `apps/web` | Functional, dense, tool-like. Users edit content all day. | Tailwind CSS v4 + DaisyUI v5 (`emerald` / `dark`) |
| **B. Public reader site** | `apps/ducth-dev-website` | Editorial, calm, typographic. Visitors read long articles. | Hand-written CSS custom properties (OKLCH) |
| **Shared** | `packages/editor-prose` | TipTap content must render the same on both surfaces. | `@tailwindcss/typography` prose rules |

Rule of thumb: **Admin = DaisyUI vocabulary. Reader = `--var` vocabulary.** Never mix them on one surface.

---

## 2. A. Admin app (`apps/web`)

### 2.1 Themes

- `emerald`: default, light.
- `dark`: dark mode.
- Values below are the **stock DaisyUI v5 theme values**. The app does not override them.

### 2.2 Color tokens (DaisyUI semantic names)

Use the token name in class form (`bg-primary`, `text-base-content`, `border-base-300`) or as a variable (`var(--color-primary)`).

| Token | `emerald` (light) | `dark` |
|---|---|---|
| `primary` | `oklch(76.662% 0.135 153.45)` | `oklch(58% 0.233 277.117)` |
| `primary-content` | `oklch(33.387% 0.04 162.24)` | `oklch(96% 0.018 272.314)` |
| `secondary` | `oklch(61.302% 0.202 261.294)` | `oklch(65% 0.241 354.308)` |
| `secondary-content` | `oklch(100% 0 0)` | `oklch(94% 0.028 342.258)` |
| `accent` | `oklch(72.772% 0.149 33.2)` | `oklch(77% 0.152 181.912)` |
| `accent-content` | `oklch(0% 0 0)` | `oklch(38% 0.063 188.416)` |
| `neutral` | `oklch(35.519% 0.032 262.988)` | `oklch(14% 0.005 285.823)` |
| `neutral-content` | `oklch(98.462% 0.001 247.838)` | `oklch(92% 0.004 286.32)` |
| `base-100` | `oklch(100% 0 0)` | `oklch(25.33% 0.016 252.42)` |
| `base-200` | `oklch(93% 0 0)` | `oklch(23.26% 0.014 253.1)` |
| `base-300` | `oklch(86% 0 0)` | `oklch(21.15% 0.012 254.09)` |
| `base-content` | `oklch(35.519% 0.032 262.988)` | `oklch(97.807% 0.029 256.847)` |
| `info` | `oklch(72.06% 0.191 231.6)` | `oklch(74% 0.16 232.661)` |
| `success` | `oklch(64.8% 0.15 160)` | `oklch(76% 0.177 163.223)` |
| `warning` | `oklch(84.71% 0.199 83.87)` | `oklch(82% 0.189 84.429)` |
| `error` | `oklch(71.76% 0.221 22.18)` | `oklch(71% 0.194 13.428)` |

Text on a filled semantic color is always the paired `*-content` token (`btn-primary` takes care of this).

**Theme shape tokens (stock):**

| Token | `emerald` | `dark` |
|---|---|---|
| `--radius-selector` (badges, checkbox) | `1rem` | `0.5rem` |
| `--radius-field` (btn, input, select) | `0.5rem` | `0.25rem` |
| `--radius-box` (card, modal, alert) | `1rem` | `0.5rem` |
| `--border` | `1px` | `1px` |

### 2.3 Typography

- **UI font:** `font-family: 'Roboto', Inter, Avenir, Helvetica, Arial, sans-serif;`
- **Editor and preview content:** the `prose` class from `@tailwindcss/typography`, applied to TipTap output (see §4).
- **Scale:** use Tailwind's default scale only (`text-xs`, `text-sm`, `text-base`, `text-lg`, `text-xl`, `text-2xl`). Page titles are `text-2xl font-semibold`, card titles are `card-title`, and tables and dense UI use `text-sm`.

### 2.4 Components (by frequency of use)

| # | Component | Classes in use | Usage notes |
|---|---|---|---|
| 1 | **Button** | `btn` + size `btn-xs` / `btn-sm` + variant `btn-primary` · `btn-ghost` · `btn-outline` · `btn-circle` · `btn-error` · `btn-warning` · `btn-success` · `btn-secondary` | One `btn-primary` per view/form for the main action. `btn-ghost` for toolbar/row actions. `btn-error` only for destructive actions, ideally confirmed in a modal. `btn-circle` + `btn-sm`/`btn-ghost` for icon-only buttons; these need an `aria-label`. |
| 2 | **Toast** | `toast` (+ `toast-end`, `toast-bottom`) wrapping `alert alert-success` / `alert-error` | Transient feedback after save, delete, or publish. Auto-dismiss on success, keep on error. |
| 3 | **Input** | `input input-bordered` (+ `input-sm`, `w-full`) | Always with a visible `<label>`. Errors: `input-error` plus helper text. |
| 4 | **Loading** | `loading loading-spinner loading-sm` | Inline in buttons while a request runs (disable the button). Use skeleton for page loads. |
| 5 | **Alert** | `alert` + `alert-info` / `alert-success` / `alert-warning` / `alert-error` | Persistent, in-flow messages. Always pair the color with an icon and text. |
| 6 | **Table** | `table table-zebra` (+ `table-sm`), inside `overflow-x-auto` | Content lists (posts, pages, media). Row actions on the right as `btn-ghost btn-xs`. |
| 7 | **Select** | `select select-bordered` (+ `select-sm`) | Status, locale, and category filters. |
| 8 | **Modal** | `<dialog class="modal">` › `modal-box` › `modal-action`; `<form method="dialog" class="modal-backdrop">` | Confirmations (delete, unpublish) and small forms. The primary action sits on the right in `modal-action`. |
| 9 | **Badge** | `badge badge-sm` + `badge-ghost` / `badge-primary` / `badge-secondary` / `badge-outline` | Status and taxonomy labels (Draft = `badge-ghost`, Published = `badge-primary`, Tag = `badge-outline`). |
| 10 | **Card** | `card` (`bg-base-100`, `shadow-sm` or bordered) › `card-body` › `card-title` | Dashboard tiles and grouped settings. |
| 11 | **Checkbox** | `checkbox` (+ `checkbox-sm`) | Bulk selection in tables, boolean settings. |
| 12 | **Menu** | `menu` (`bg-base-200`, full height) with `menu-title`, `<li><a class="menu-active">` | Left navigation. |
| 13 | **Skeleton** | `skeleton h-4 w-…` | Placeholders while lists or editors load. |
| 14 | **Textarea** | `textarea textarea-bordered` | Excerpt, SEO description. Use TipTap, not this, for article body. |
| 15 | **Breadcrumbs** | `breadcrumbs text-sm` › `ul > li > a` | Under the top bar on every page except the dashboard. |
| 16 | **Top bar** | `navbar bg-base-100 border-b border-base-300` | Page/site name left; theme toggle and user menu right. |

### 2.5 Layout

```
┌──────────┬───────────────────────────────────────────┐
│          │ Top bar (navbar)                           │
│  Left    ├───────────────────────────────────────────┤
│  menu    │ Breadcrumbs                                │
│ (menu,   │ Page title ·············· [primary action] │
│ base-200)│ Content area (cards / table / editor)      │
│          │                                            │
└──────────┴───────────────────────────────────────────┘
```

- The left menu is fixed-width (about 16rem) on `bg-base-200`. On mobile it collapses into a `drawer`.
- The content area sits on `bg-base-100` with `p-4 md:p-6` padding and stacks vertically with `gap-4`.

### 2.6 Usage rules

- **Prefer DaisyUI classes and theme variables over custom colors.** Need a tint or a hairline? Derive it from the theme:
  `border-color: color-mix(in oklch, var(--color-base-content) 10%, transparent);`
- Never write hex or rgb colors, and never use raw Tailwind palette colors (`bg-green-500`) in admin UI. They don't switch with the theme.
- Semantic colors mean what they say: `success` confirms, `warning` cautions, `error` signals destruction or failure, `info` is neutral help.
- Dense controls (`btn-xs`, `btn-sm`) are fine inside tables and toolbars. Standalone primary actions use the default size so they meet the 44px touch target.

---

## 3. B. Public reader site (`apps/ducth-dev-website`)

### 3.1 Color tokens

Set on `:root`. Dark values apply under `prefers-color-scheme: dark` or the manual theme toggle.

| Token | Light | Dark | Role |
|---|---|---|---|
| `--bg` | `oklch(92% 0.032 70)` | `oklch(13% 0.028 260)` | Page ground |
| `--surface` | `oklch(97% 0.015 70)` | `oklch(17% 0.032 260)` | Raised panels, drawer, cards |
| `--fg` | `oklch(18% 0.055 260)` | `oklch(95% 0.018 85)` | Body text |
| `--muted` | `oklch(42% 0.022 260)` | `oklch(68% 0.015 252)` | Meta text, captions |
| `--border` | `oklch(82% 0.022 78)` | `oklch(28% 0.022 252)` | Hairlines, dividers |
| `--accent` | `oklch(50% 0.22 28)` | `oklch(66% 0.19 28)` | Eyebrow dot, links, highlights |
| `--accent-ink` | `oklch(95% 0.05 30)` | `oklch(25% 0.075 28)` | Tinted fill behind accent text |
| `--ink-deep` | `oklch(12% 0.055 260)` | `oklch(98% 0.012 85)` | Button fill/border (inverts in dark) |
| `--ink-ground` | `oklch(12% 0.055 260)` | `oklch(9% 0.024 260)` | Always-dark band (footer/hero ink block) |
| `--on-ink` | `oklch(95% 0.018 85)` | *(not overridden)* | Text on `--ink-ground` |
| `--success` | `oklch(46% 0.14 155)` | *(not overridden)* | Positive state |
| `--warn` | `oklch(72% 0.15 72)` | *(not overridden)* | Caution state |
| `--danger` | `oklch(54% 0.22 25)` | *(not overridden)* | Error state |

> *Not overridden*: the codebase sets no dark value for these, so they keep their light values in dark mode.

### 3.2 Spacing and layout

| Token | Value |
|---|---|
| `--space-1` | 4px |
| `--space-2` | 8px |
| `--space-3` | 12px |
| `--space-4` | 16px |
| `--space-5` | 24px |
| `--space-6` | 32px |
| `--space-7` | 48px |
| `--space-8` | 64px |
| `--space-9` | 96px |
| `--space-10` | 128px |
| `--container` | 1240px |
| `--gutter` | `clamp(20px, 4vw, 48px)` |

Page wrapper: `max-width: var(--container); margin-inline: auto; padding-inline: var(--gutter);`

### 3.3 Typography

| Token | Stack | Used for |
|---|---|---|
| `--font-display` | `'Noto Serif Display', Georgia, serif` | Article titles, section headings, wordmark |
| `--font-body` | `'Inter', system-ui, sans-serif` | Body copy, UI, buttons |
| `--font-mono` | `'JetBrains Mono', ui-monospace, monospace` | Code, dates/meta where tabular |

### 3.4 Radii

| Value | Used for |
|---|---|
| `2px` | Small marks (tags, inline code, highlights) |
| `4px` | Buttons, theme toggle |
| `999px` | Pill language switch |
| `50%` | Avatar, dots |

### 3.5 Motion

- All interactive transitions run at `160ms ease-out` (color, background, border, transform).
- Under `prefers-reduced-motion: reduce`, drop the transitions.

### 3.6 Components

| Component | Spec |
|---|---|
| **`.button`** | `min-height: 44px; padding: 10px 18px; border: 1px solid var(--ink-deep); border-radius: 4px; background: var(--ink-deep); color: var(--bg); font-weight: 600;` The secondary form inverts it: transparent background, `color: var(--ink-deep)`. |
| **Theme toggle** | 44×44px, `border: 1px solid var(--border)`, `border-radius: 4px`, icon centered. It needs an `aria-label` and `aria-pressed`. |
| **Pill language switch** | `border-radius: 999px`, segments at `font-size: 12px; font-weight: 600; letter-spacing: .04em;`. The active segment is filled with `--ink-deep` and uses `--bg` text. Each segment needs a 44px tap area. |
| **Eyebrow** | Small uppercase label preceded by a **6px `--accent` dot** (`border-radius: 50%`). |
| **Wordmark** | **36px round avatar** (`border-radius: 50%`) plus the site name in `--font-display`. |
| **Mobile navigation drawer** | `max-width: 360px` sliding from the right edge, with a `border-left: 1px solid var(--border)` and a soft shadow on `--surface`. Focus is trapped inside it and Esc closes it. |

### 3.7 Usage rules

- Every color comes from a `--var`. Accent is a highlight, not a fill: use it for dots, links, and small marks, never large backgrounds.
- Minimum touch target is **44px** for every interactive element.
- Long text stays at 65–75 characters per line (`max-width: 68ch` on article body).

---

## 4. Shared rules

### 4.1 Article rendering contract (`packages/editor-prose`)

- TipTap JSON/HTML must **render identically** in the admin editor and preview (inside `prose`) and on the public site.
- Both surfaces import the same `editor-prose` stylesheet and node set. Don't restyle a node (headings, blockquote, code, lists, images, tables) on only one surface.
- Prose colors map to each surface's tokens: admin maps them to `base-content` and its tints, the reader site to `--fg`, `--muted`, `--border`, and `--accent`. Spacing, sizes, and structure are shared.
- Adding a TipTap extension means adding its prose styles to `editor-prose`, not to an app.

### 4.2 Accessibility

- **Contrast:** WCAG AA. Body text needs 4.5:1, and large text and UI graphics need 3:1. Check both themes separately.
- **Touch targets:** 44px minimum (reader site everywhere, admin for standalone actions).
- **Focus:** always visible. Admin uses the DaisyUI focus outline, the reader site a 2px `--accent` outline with a 2px offset. Never `outline: none` without a replacement.
- **Color scheme:** respect `prefers-color-scheme` on first load. A manual toggle overrides it and the choice is persisted.
- Never use color alone for meaning. Pair it with text or an icon (status badges, alerts).

---

## 5. Do / Don't

| ✅ Do | ❌ Don't |
|---|---|
| Admin: `btn btn-primary`, `bg-base-200`, `text-base-content` | Admin: `bg-[#10b981]`, `bg-green-500`, inline hex |
| Admin: `color-mix(in oklch, var(--color-base-content) 10%, transparent)` for hairlines | Admin: hard-coded `#e5e7eb` borders |
| Reader: `background: var(--surface); color: var(--fg)` | Reader: DaisyUI classes or Tailwind utilities |
| Reader: `--font-display` for headings only | Reader: serif in buttons, UI labels, or body copy |
| Use one primary action per view | Put two solid primary buttons side by side |
| Style TipTap nodes in `editor-prose` | Override prose styles in one app only |
| Keep focus rings visible | Hover states that lighten text to gray |
| Use the 160ms ease-out motion (reader) | Long or decorative animations |

---

## 6. How to use this in mockups

Instructions for a designer agent producing HTML mockups of new My-CMS features:

1. **Pick the surface first.** If the feature is an editor, settings page, list, or dashboard, it belongs in the **Admin app**. If it's something a visitor reads, it belongs on the **reader site**. A mockup never mixes the two.
2. **Admin mockups:**
   - Use DaisyUI v5 class names exactly as listed in §2.4 (`btn btn-primary btn-sm`, `input input-bordered`, `table table-zebra`, `modal-box`…) and set `data-theme="emerald"` (and offer `dark`).
   - Start from the §2.5 layout shell: left `menu`, top `navbar`, `breadcrumbs`, then the content area.
   - Font: Roboto.
3. **Reader mockups:**
   - Copy the `:root` token block from §3 (or from `index.html`) verbatim and style only with `var(--…)`, using the `--space-*` scale for every gap.
   - Reuse `.button`, the eyebrow, the wordmark, the theme toggle, and the pill switch as specified.
   - Fonts: Noto Serif Display, Inter, and JetBrains Mono.
4. **Never invent** new colors, fonts, radii, or shadows. If something seems missing, use the closest existing token and flag the gap in your notes.
5. **Article content** in either surface uses the shared prose styles (§4.1).
6. **Ship both themes** and meet §4.2 (AA contrast, 44px targets, visible focus).
7. Use `index.html` as the copy-paste source for markup and token blocks.
