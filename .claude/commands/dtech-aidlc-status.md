---
description: dtech-aidlc — show open intents and the next action
argument-hint: [intent-id]
---
Run MCP tool `status` (or `dtech-aidlc status $ARGUMENTS`). Show each intent as one line: id, title, current stage, stage status.
Then say the one next action: the slash command to run, or the gate the human decides. The gate is an AskUserQuestion that the stage command asks; `dtech-aidlc back <id> <stage> --note "..."` goes back to an earlier stage.
