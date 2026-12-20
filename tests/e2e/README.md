# Moodle interoperability on Linux

From the repository root, run:

```sh
python3 tests/e2e/run.py
```

Use a local Linux Docker Engine with host networking, Python 3.12 or later, Node.js 20 or later, npm, OpenSSL, `certutil` (from `libnss3-tools` on Debian), Chromium's Linux runtime libraries and the repository's Rust toolchain. The first run downloads the pinned Moodle sources, official Moodle PHP and PostgreSQL images, npm dependencies and Playwright Chromium. Set `REPLDELTA_MOODLE_ARCHIVE` to a local copy of the matching Moodle archive to skip its download. The harness verifies the archive SHA-256 in either case.

The harness creates a synthetic site using Moodle core APIs, starts an isolated PostgreSQL container with separate roles and databases, and launches through the course page in Chromium. Both HTTPS origins bind to loopback. TLS uses a per-run CA trusted in the private browser profile, the disposable Moodle container and the sender process. The harness removes its containers and private temporary directory when it exits.

Stock Moodle 4.5.8 grants result-read and score permissions together when grade synchronization is enabled. The first learner uses that grant as issued. For the second, the harness first checks the actual saved grant and then narrows it locally to score-only. The sender must reject a result read before any AGS call and still send both scores without requesting read access. Moodle must also reject a direct result read made with an actual score-only token. The instructor's grader report must display 95 for both learners in one activity column and Moodle's grade history must record 40 then 95 for both.

The browser verifies the empty launch page reports SEB hashes unavailable in ordinary Chromium. Physical Windows and macOS SEB checks use a separate lab setup.
