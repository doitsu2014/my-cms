---
name: ui-ux-design
description: Design user interfaces and UX flows for AI-DLC design-stage intents. Use when an intent adds or changes a user-facing screen, interaction, responsive layout, or visual design; produce a reviewable HTML mockup alongside the specification.
---

# UI/UX design

Apply this skill when an approved intent affects a user interface. For non-UI intents, do not create a mockup.

1. Read the intent, relevant existing screens, design tokens and project design guidance. Identify the users, tasks, affected screens, important interaction states, accessibility needs and desktop/mobile behavior. Preserve the existing design system unless the intent directs otherwise.
2. Design the affected flow, including meaningful loading, empty, error, success and destructive-action states when relevant. Distinguish assumptions from confirmed requirements; ask the user when a product decision is unresolved.
3. Where standard agent restrictions permit, create `mockups/design-preview.html` under the current intent directory without overwriting an existing file. If restrictions prevent it, surface the conflict for human review rather than overriding them. Make it a self-contained HTML document that opens locally without a server or external dependencies. Use representative, clearly labeled sample data, semantic HTML, keyboard-accessible controls, visible focus, responsive layouts and readable contrast. Implement only enough interaction to review the proposed flow; do not connect to real services or perform destructive actions.
4. In the specification's Screen designs section, link any mockup by relative path and map depicted screens and interactions to requirement IDs and relevant system paths; state where evidence is unavailable. Describe its scope, assumptions, important states and any intentionally nonfunctional controls. List this skill under Skills applied. Ensure acceptance criteria cover the user-facing behavior rather than treating the mockup as production implementation.
5. Check that the document opens, its relevant controls work as represented, and its layout remains usable at desktop and mobile widths. Report any checks that could not be performed. Present the mockup with the spec at the design review gate; approval remains the user's decision.
