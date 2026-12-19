# A programming exercise inside a Moodle course

The proposed university release has two entry points. A student can open the exercise directly in Moodle or select it from the optional REPL-Delta course block. Both open the same [full-page External tool activity](../ARCHITECTURE.md), with the same draft, attempt history and gradebook item.

## Student workspace

Borrow the short edit, check and revise cycle from [CodeRunner's feedback table](https://coderunner.org.nz/pluginfile.php/1746/mod_resource/content/2/CodeRunnerArticlePublishedForm.pdf#page=2). Give the student a modern, single-file browser IDE. Keep the statement, code and visible test results together. The same workspace runs in practice and supervised exams.

### Example after a visible test

```text
Sum two integers       Python       Draft saved       12 min remaining
┌──────────────────────────┬─────────────────────────────────────────┐
│ Problem                  │ main.py                                 │
│ Read two integers.       │ 1   a, b = map(int, input().split())    │
│ Print their sum.         │ 2   print(a - b)                        │
│                          │                                         │
│ Example input    2 3     │                                         │
│ Example output   5       │                                         │
├──────────────────────────┴─────────────────────────────────────────┤
│ [Run visible tests]       [Hand in]              [Attempts]        │
│ Visible test      Input       Expected       Actual       Result   │
│ 1                 2 3         5              -1           Failed   │
└────────────────────────────────────────────────────────────────────┘
```

1. **Read and edit.** Show the allowed language, starter source, line numbers, syntax highlighting, indentation, bracket matching, search and undo. Offer a resizable split on wide screens and keyboard-accessible tabs on narrow screens. Preserve the cursor and edits when switching panels.
2. **Run visible tests.** Show input, expected output, actual output and a text verdict for each public case. Link a compiler diagnostic to its source line where available. Label stale results after an edit. A run never changes a grade.
3. **Hand in.** Submit the current buffer. Distinguish a saved draft from a confirmed attempt. Show the server timestamp and receipt once stored. Keep the editor usable during grading and mark an uncertain response as pending confirmation.
4. **Review attempts.** List every receipt, grading state and score. Mark the best attempt and show grade delivery status separately. Keep hidden inputs, expected answers, output and case details private. At closing, switch to the read-only views allowed by the [exam policy](moodle-seb.md).

Use [CodeMirror 6](https://codemirror.net/docs/guide/) with local, on-demand language extensions and a plain text fallback. Test keyboard-only operation, focus order, readable diagnostics and non-color verdicts on both client classes. Stay within the [editor budgets](evaluation.md). Keep language servers, an interactive shell, remote extensions and repository management outside the initial IDE.

## Moodle plugin

Build `block_repldelta` as a small, optional PHP [course block](https://moodledev.io/docs/5.2/apis/plugintypes/blocks) under `moodle/blocks/repldelta/` in the monorepo. Its job is to give students one course index of programming exercises. Universities without permission to install plugins can use the standard activity alone.

| Role | Workflow |
| --- | --- |
| Administrator | Register the Rust tool once. Choose **Existing window** and make it available in Moodle's [activity chooser](https://docs.moodle.org/503/en/LTI_External_tool_activity). If the block is installed, select the registered tool type it should list. |
| Instructor | Create one External tool activity per exercise. Enable grade acceptance. Bind a reviewed exercise revision through an instructor launch. Add the block to the course if desired. |
| Student | Open a visible activity from either entry point, edit, run tests and hand in. Return through either route to see the same attempts. |

List only matching activities in course order. Respect [Moodle visibility and availability](https://moodledev.io/docs/5.3/apis/plugintypes/mod/visibility), the current user's permission to view the activity and its course-page visibility. Exclude hidden, restricted, unlisted and unrelated activities. Use the [Moodle activity URL](https://github.com/moodle/moodle/blob/MOODLE_501_STABLE/public/mod/lti/view.php#L84-L108) so Moodle checks access and performs the signed launch. The Rust web service enforces exam access. A direct link to the editor would skip the launch.

The block needs no grader credentials, direct network calls, copied source, grade storage or extra grade column. Removing it leaves the External tool activities intact. A copied course needs a fresh binding before accepting attempts. Verify that a new course cannot inherit another cohort's submissions.

## Distribution for universities

Offer a self-hosted open-source release. A university that wants assistance could purchase installation, integration, training, upgrades or support. Keep the self-hosted path usable without a paid subscription. Pricing, support commitments and license selection remain open.

Deliver the server and Moodle packages separately.

1. **Linux release.** Ship the three Rust executables, service definitions, database migrations, local IDE assets, Nix profiles and an offline toolchain preparation guide. Include a configuration example without secrets, source, backup and recovery instructions, and a test course.
2. **Optional Moodle ZIP.** Package the `repldelta/` block directory with a version manifest, capability definitions, English and Spanish strings, setup instructions and tests. The ZIP contains no native executables. The grader can run on a different host from Moodle.

Publish a compatibility matrix for Moodle, PHP, PostgreSQL, Linux and both SEB clients. Include a capacity report and a channel for security reports. Review licenses, third-party notices and distribution terms before publication.

For release acceptance, start with a clean second Moodle site and a separate grader installation. Ask an administrator to follow only the packaged guide. Verify the exercise flow without the block, install it, repeat via both links, upgrade it and remove it. Confirm that grades and attempts survive. Check that no UTN hostnames, IDs, credentials or real submissions ship in the package.
