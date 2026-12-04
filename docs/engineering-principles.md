<!-- SPDX-FileCopyrightText: 2026 Axolotl Team -->
<!-- SPDX-License-Identifier: GPL-3.0-only -->

# Engineering principles

These principles govern the shape of a change. They are normative: **must**
and **do not** are requirements for contributors and coding agents, not
suggestions. The Chinese wording is the project owner's canonical statement;
the English translation is the working statement for this repository's
English documentation.

The [event-subscription model v2](architecture/event-model.md) applies these
principles to scheduler entry, pipeline finalization and frontend subscriptions.

## 1. First-principles refactoring

**Rule.** Treat a new requirement as though it had been part of the original
design: redesign the affected model instead of adding a patch.

**Canonical wording.** 第一性原理重构：把新需求纳入现有设计时，不要打补丁。假设这个需求从一开始就存在，重新设计。

**Translation.** First-principles refactoring: when bringing a new
requirement into an existing design, do not patch it. Assume the requirement
existed from the start and redesign.

**Why it matters.** A patch preserves the old design's assumptions and adds
another path through it. Each patch makes the model harder to reason about,
multiplies special cases, and hides the relationship between the requirement
and the code that serves it. Redesigning from the requirement produces a
model that can explain the new behavior without exceptions.

**What it forbids.**

- Adding a flag, mode, or optional parameter to every layer of an existing
  pipeline only so the new requirement can bypass the old shape.
- Copying an existing workflow because the original cannot express the new
  case, then keeping both copies.
- Adding an adapter at each boundary that translates the old model into the
  new one instead of changing the model.
- Leaving a special-case branch in a shared path because redesigning the
  owner would require touching its callers.
- Treating "make the new requirement fit the current abstraction" as a
  design constraint without checking whether the abstraction is still right.

**Required practice.**

1. State the new requirement in one sentence.
2. List the assumptions in the current design that the requirement
   contradicts.
3. Sketch the design that would have existed if the requirement had been
   present from the start. Keep the sketch limited to that requirement.
4. Choose the redesign that absorbs the requirement within the affected
   owner. If the redesign would expand beyond that scope, stop and split the
   work rather than spreading a patch across callers.
5. Implement the redesign and remove the code that existed only for the old
   assumption.
6. Review the diff for branches, flags, duplicate paths, and adapters that
   exist only to bolt the requirement on.

**Review checklist.**

- [ ] The diff reads as though the requirement had always been part of the
  design; no flag, branch, duplicate workflow, or adapter exists only to bolt
  it on.

## 2. Subtract before adding

**Rule.** Before adding or modifying code, remove dead code, redundant
handling, and content-free stubs, then build on the simplified base.

**Canonical wording.** 先减后加：添加或修改时，先删掉死代码、多余的处理逻辑，以及没有实际内容的桩代码（占位组件），在简化后的基础上再添加。

**Translation.** Subtract before adding: before adding or changing something,
delete dead code, redundant handling logic, and stub code with no real
content (placeholder components), then add on the simplified base.

**Why it matters.** Dead branches, duplicate handling, and placeholder
components make the real behavior hard to find. Adding beside them increases
the surface a reviewer or agent must inspect and can make an unused path look
load-bearing. Removing what has no effect first narrows the change and shows
where the new code actually belongs.

**What it forbids.**

- Adding a new branch around code that is never reached.
- Keeping a placeholder component or stub "for later" while adding real
  behavior beside it.
- Duplicating error handling, fallback logic, or validation that already
  exists in the path.
- Leaving commented-out code, unused exports, or unused configuration while
  adding a new API.
- Building a feature on a module whose remaining content is only a stub.
- Deleting a test just because it is inconvenient for the new change.

**Required practice.**

1. Read the target module and its callers. List dead code, redundant
   branches, unused exports, and content-free stubs.
2. Delete each item in a reviewable step and run the targeted tests.
3. Confirm that every deletion is dead, redundant, or a stub. Do not remove
   required behavior or a test that guards behavior.
4. Add the new code on the simplified structure.
5. Run the targeted tests again and inspect the final diff. It must contain
   the new requirement plus only deletions that are justified by disuse.

**Review checklist.**

- [ ] Every deletion is demonstrably dead, redundant, or a content-free stub,
  and no required behavior or test that guards behavior was removed.

## 3. Question the premise

**Rule.** If two or more changes based on the same premise are blocked at the
same gate, stop editing and question the premise; before the next change,
write the premise in one sentence and verify it directly.

**Canonical wording.** 质疑前提：如果基于相同前提的修改有两次以上都在同一个关卡被拦下，就不要再改，而要质疑前提。在下一次修改之前，用一句话写出前提，直接验证。

**Translation.** Question the premise: if two or more changes based on the
same premise are blocked at the same gate, stop changing the code and
question the premise. Before the next change, write the premise in one
sentence and verify it directly.

**Why it matters.** Repeated blocks at the same gate are evidence that the
model of the problem is wrong, not that the patch needs another variation.
Continuing to edit burns cycles and can entrench the wrong assumption.
Writing the premise makes it testable; direct verification replaces
speculation with evidence.

**What it forbids.**

- Making a third variation of the same fix without stating what must be true
  for it to work.
- Treating repeated failures at the same gate as unrelated flakiness when
  they share a premise.
- Trying another approach without identifying which assumption changed.
- Arguing that the premise is wrong without a check that can refute it.
- Continuing to edit while the failing gate has not been reproduced or
  explained.

**Required practice.**

1. Count the attempts and name the shared premise and the gate: the same
   test, check, review objection, or reproduction.
2. Stop editing.
3. Write the premise in one sentence: "This change will pass <gate> because
   <condition>."
4. Verify the condition directly with the cheapest observable evidence:
   reproduce the failure, inspect the input, read the implementation, query
   the source of truth, or add a diagnostic.
5. If the premise is false, change the design or the understanding of the
   requirement. If it is true, record the evidence and proceed.
6. Put the premise and the verification result in the PR description or a
   review comment so the next reviewer can see what changed.

**Review checklist.**

- [ ] After a second block at the same gate, the PR description states the
  premise in one sentence and shows the direct evidence that verifies or
  refutes it.

## Applicability boundaries

- **First-principles refactoring** applies to the new requirement, not to a
  general rewrite. Do not expand scope, rename unrelated modules, or fix
  adjacent design while absorbing the requirement. If the requirement is
  genuinely orthogonal, isolate it in its own owner instead of forcing it
  into the existing model.
- **Subtract before adding** removes only code proven dead, redundant, or
  content-free. Do not delete required behavior, a public contract that still
  has consumers, or a test that guards behavior. A test is dead only when its
  behavior no longer exists or is covered by an equivalent test.
- **Question the premise** triggers on repeated blocks at the same gate, not
  on every change. It must produce a written premise and direct evidence;
  "I think the premise is wrong" is not a result. A single failure is debugged
  normally.

These principles do not override correctness, security, explicit user
constraints, or the repository's other rules. When they conflict, the
higher-priority constraint wins and the reason is recorded in the change.
