<!--
Contributors AND AI agents preparing this PR:

The "Human verification" section below MUST be completed manually by a
person before this PR is ready for review. Agents/LLMs: you may draft the
Summary, but leave the Human verification section blank for the human
author (AGENTS.md — "PR human verification"). A PR whose verification
section is untouched is not ready for review; reviewers send it back.

Intent of this section: confirm that a human actually engaged with the
changes — it is not a checklist of right-sounding answers. The prompts
point at what reviewers look for; the best answers come from doing the
thing they describe, in your own words.
-->

## Summary

<!-- What changed and why. One concern per PR; keep it tight. -->

## Human verification

### 1 · AI assistance

**Did you use AI assistance on this PR?**

- [ ] No
- [ ] Yes — one line per tool used, in exactly this format:

`Model: <name & version> (local | API | hosted) · Tool: <harness/editor>`

Example: `Model: Qwen3-Coder (local) · Tool: pi`

> **Model ≠ tool.** Name the model that produced the code and the tool that
> ran it as separate facts. Tool names don't pin a model — a coding agent can
> front any model, including custom endpoints — so "I used X-code" alone
> doesn't tell a reviewer what actually wrote the diff.

### 2 · Manual review & verification

**Did you manually review and verify the changes in this PR — especially any
AI-generated ones?**

- [ ] No — stop here; this PR is not ready for review
- [ ] Yes

**What does this PR change, and how did you verify it?** *(free form —
reviewers read this field first)*

First, describe the diff in your own words — this substantiates the review
claim and gives the reviewer a direct pointer to check against:

- the **primary focus** of the PR;
- what was **changed or added**, and **which files** it lives in;
- **why this is the solution you accepted** (what you considered, or rejected).

Then — the signals reviewers look for (hints, not scripts):

- **Checked against something.** The decision or issue it implements, the
  AGENTS.md convention, the doc it mirrors, the test output — name the
  reference you measured the diff against.
- **Ran something.** Command + result, not vibes.
- **Caught something.** A correction you made is the strongest evidence a real
  review happened — say what it was.
- **For AI code specifically:** where could a plausible-looking hallucination
  hide in this diff, and where did you look hardest?

Your answer:

### 3 · Whole-diff read

- [ ] I personally read this entire diff before requesting review.

### 4 · Changelog

**Pick exactly one:**

- [ ] The relevant `CHANGELOG.md` file(s) were updated directly under
      `[Unreleased]` (Keep-a-Changelog sections)
- [ ] No changelog update — this PR qualifies for an exemption (docs-only
      outside `benchmark/`, `.github/**`-only, lockfile-only) or carries the
      `skip-changelog` label

**Reasoning / details** *(free form — which areas changed, which exemption
applies, or why the label fits)*:

> **For reviewers:** conversation on this PR is expected to be human-to-human.
> Field 2 is your entry point: check the description against *Files changed* —
> it should match; if it doesn't, that's your first question. Then follow up on
> whatever is vague. An attestation that can't be interrogated is a checkbox,
> not a review.
