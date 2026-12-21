# Exercise editor assets

The Rust web application serves the checked-in editor bundle. Rebuild from the repository root with Node.js 22 or later.

```sh
npm --prefix web/editor ci --ignore-scripts --no-audit --no-fund
npm --prefix web/editor run build
```

The build fails above 250 KiB gzip for the initial CodeMirror and workspace JavaScript combined. It packages the licenses of the bundled dependencies. Open `/workspace?editor=plain` during an active launch to measure the plain text area without downloading CodeMirror.
