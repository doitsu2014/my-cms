---
name: tailwind-daisyui
description: Styling and accessibility conventions with Tailwind CSS 4 and daisyUI 5 for the my-cms frontends. Use when writing or reviewing markup, styles, themes or UI interactions in a dtech-aidlc build.
---

# Tailwind CSS + daisyUI

Applies to `apps/web` and `apps/ducth-dev-website`. Both use Tailwind CSS 4 with daisyUI 5 and `@tailwindcss/typography`. Article HTML is styled by the shared `packages/editor-prose` contract, so admin preview and public site render the same way.

## Styling
- Use daisyUI components (`btn`, `modal`, `card`, `drawer`, `alert`, `badge`, …) and their modifiers before writing custom classes.
- Use theme colors (`primary`, `base-100`, `base-content`, `error`, …), not raw hex or arbitrary values, so light and dark themes keep working.
- Compose with Tailwind utilities in markup. Add CSS only for what utilities cannot express, in the app's existing stylesheet (for example `src/app/admin/admin.css`).
- No inline `style` except for values computed at runtime.
- Mobile first: base classes for small screens, `sm:`/`md:`/`lg:` for larger ones.
- Rendered article content uses `prose` classes and the `editor-prose` package. Do not restyle article elements per page.

## Accessibility
- Use native elements: `<button>` for actions, `<a>` for navigation, `<dialog>` for modals (via `ModalDialog` in the admin), `<label>` for every input.
- Every interactive element is keyboard reachable and has a visible focus style; do not remove outlines without a replacement.
- Icon-only buttons (`lucide-react`) need an `aria-label`. Decorative icons get `aria-hidden="true"`.
- Images have meaningful `alt` text, or `alt=""` when decorative.
- Do not use color alone to show state; pair it with text or an icon. Keep text contrast readable in every theme.
- Announce async results (toasts, inline errors) and link form errors to their fields with `aria-describedby`.

## Review
- Check new UI in both light and dark themes and at a narrow mobile width.
- If the intent has a design mockup from the design stage, match it, and report any difference you had to make.
