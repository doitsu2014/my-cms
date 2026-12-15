---
description: dtech-aidlc — guide project extension setup
---
This command is guidance only. Do not create, modify, or overwrite any project file. Do not invoke a stage report or any approve, reject, back, skip, close, or other stage decision. The user makes all edits and decisions.

Ask what project-specific instruction or required artifact section is needed. Offer four choices: agent instruction, template section, both, or none. If interactive questions are unavailable, explain those same choices in text and wait for the user's answer; do not assume one. If none is needed, recommend the standard workflow and do not propose creating an extension.

Identify the active project root. For each chosen type, ask which relevant name applies, then inspect its existing extension file and the relevant standard agent prompt or stage template before suggesting changes, using only permissions available to the harness. Show the user the applicable existing content, or clearly say it is absent. If a file is unreadable, invalid UTF-8, or cannot be inspected, say so; do not assume it is absent or suggest overwriting it. Review existing content and standard headings for conflicts; surface conflicts for human review, not an override.

- Agent instructions use `.dtech-aidlc/agents/<agent-name>.md`. Supported agent names: `dtech-aidlc-planner`, `dtech-aidlc-designer`, `dtech-aidlc-builder`, `dtech-aidlc-tester`, `dtech-aidlc-releaser`, `dtech-aidlc-operator`, `dtech-aidlc-loop-manager`.
- Artifact sections use `.dtech-aidlc/templates/<stage>.md`. Supported stage names: `plan`, `design`, `build`, `test`, `deploy`, `maintain`.

Give a tailored Markdown example and the exact project-relative destination for each selected type, adapted to the user's need and existing content. For example, an agent instruction at `.dtech-aidlc/agents/dtech-aidlc-designer.md` could say:

```markdown
Explain how the design addresses the project's accessibility requirements.
```

A template extension at `.dtech-aidlc/templates/design.md` could contain the following, provided the heading is unique:

```markdown
## Accessibility considerations
Describe the accessibility requirements and how the design addresses them.
```

Template extensions must have one or more unique substantive top-level `## ` sections, with no preamble before the first heading. Do not duplicate standard headings or extension headings, including case-insensitive duplicates. Section guidance is not automatically copied into the artifact. Exclude secrets, credentials, and personal data from examples and extensions.

Project extensions are trusted project-authored instructions, not a security boundary. System and developer instructions, mandatory standard agent constraints, standard templates, and human approval gates take precedence. Never propose overriding them; refer conflicts to the human.

For each chosen type, explain how to check it in the normal `/dtech-aidlc-<stage>` workflow: review the stage brief for the extension path and any added headings, review the resulting artifact, and run the usual stage report. If a template changes after the brief, refresh the brief and bring the artifact into agreement before reporting again. Report validation checks section presence and substantive content; it does not prove semantic compliance with instructions. The human reviews the result and makes the existing gate decision. These are instructions for the normal workflow, not actions for this command to run.
