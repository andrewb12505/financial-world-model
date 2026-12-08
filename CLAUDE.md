<!--
Claude Code compatibility shim — do NOT turn this file into a copy of AGENTS.md.

AGENTS.md holds the portable project conventions; the @import below pulls it
into Claude Code without doubling context for harnesses that read both files.
Claude-specific conventions may be appended below the import; keep AGENTS.md
free of harness-specific syntax.

Deliberately no CLAUDE.local.md in this repo: Claude Code's precedence check
treats a personal CLAUDE.local.md as a CLAUDE.md and silently suppresses
reading AGENTS.md. Personal Claude Code preferences belong in user scope
(~/.claude/CLAUDE.md); harness-agnostic ones in AGENTS.local.md.
-->

@AGENTS.md
