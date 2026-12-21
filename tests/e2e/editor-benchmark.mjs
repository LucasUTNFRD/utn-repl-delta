import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { performance } from 'node:perf_hooks';

const profiles = [
  { name: 'modeled-2019-lab', cpuSlowdown: 2, latencyMs: 20, downMbps: 20, upMbps: 10 },
  { name: 'modeled-low-end', cpuSlowdown: 4, latencyMs: 40, downMbps: 8, upMbps: 3 },
];
const repeats = 20;
const keystrokes = 10;
const draftSize = 10 * 1024;
const draftHeader = 'a, b = map(int, input().split())\nprint(a + b)\n\n';
const draftLines = Array.from({ length: 430 }, (_, index) =>
  `# Sample source line ${String(index).padStart(3, '0')}\n`).join('');
export const benchmarkDraft = (draftHeader + draftLines).slice(0, draftSize - 1) + '\n';

async function measureLaunch(browser, fixture, openCourse, launchActivity, profile, mode) {
  const context = await browser.newContext();
  context.setDefaultTimeout(60_000);
  try {
    const page = await context.newPage();
    const courseStart = performance.now();
    await openCourse(page, 'reader');
    const courseSetupMs = performance.now() - courseStart;
    if (mode === 'plain') {
      await page.addInitScript(origin => {
        if (location.origin === origin && location.pathname === '/workspace') {
          history.replaceState(null, '', '/workspace?editor=plain');
        }
      }, fixture.tool_origin);
    }
    const cdp = await context.newCDPSession(page);
    await cdp.send('Network.enable');
    await cdp.send('Network.setCacheDisabled', { cacheDisabled: true });
    await cdp.send('Emulation.setCPUThrottlingRate', { rate: profile.cpuSlowdown });
    await cdp.send('Network.emulateNetworkConditions', {
      offline: false,
      latency: profile.latencyMs,
      downloadThroughput: profile.downMbps * 1_000_000 / 8,
      uploadThroughput: profile.upMbps * 1_000_000 / 8,
    });

    const start = performance.now();
    const response = await launchActivity(page, 'reader');
    assert.equal(response.status(), 200);
    const source = page.locator(mode === 'plain' ? '#source' : '.cm-content');
    await source.waitFor();
    const launchToEditMs = performance.now() - start;

    await source.focus();
    await page.keyboard.press('Control+End');
    const textarea = page.locator('#source');
    const initialSource = await textarea.inputValue();
    assert.equal(initialSource, benchmarkDraft);
    const keysToPaintMs = [];
    for (let index = 0; index < keystrokes; index++) {
      await page.evaluate(() => {
        // Two frames allow the browser one paint opportunity after the key event.
        window.nextKeyToPaint = new Promise(resolve => {
          window.addEventListener('keydown', event => {
            requestAnimationFrame(() => requestAnimationFrame(() => {
              resolve(performance.now() - event.timeStamp);
            }));
          }, { once: true, capture: true });
        });
      });
      await page.keyboard.press('a');
      keysToPaintMs.push(await page.evaluate(() => window.nextKeyToPaint));
    }
    assert.equal(await textarea.inputValue(), initialSource + 'a'.repeat(keystrokes));

    const scripts = await page.evaluate(() => performance.getEntriesByType('resource')
      .filter(entry => entry.name.includes('/assets/pr04/') && entry.name.endsWith('.js'))
      .map(entry => ({
        file: new URL(entry.name).pathname,
        encodedBodyBytes: entry.encodedBodySize,
        transferBytes: entry.transferSize,
        decodedBodyBytes: entry.decodedBodySize,
      })));
    const editor = scripts.find(script => script.file.endsWith('/editor.js'));
    assert.equal(Boolean(editor), mode === 'codemirror');
    if (editor) assert.ok(editor.encodedBodyBytes > 0 && editor.encodedBodyBytes < editor.decodedBodyBytes);
    const encodedJavaScriptBytes = scripts.reduce((total, script) => total + script.encodedBodyBytes, 0);
    const transferredJavaScriptBytes = scripts.reduce((total, script) => total + script.transferBytes, 0);
    return { profile: profile.name, mode, courseSetupMs, launchToEditMs, keysToPaintMs,
      encodedJavaScriptBytes, transferredJavaScriptBytes, scripts };

  } finally {
    await context.close();
  }
}

function p95(samples) {
  const sorted = [...samples].sort((a, b) => a - b);
  return sorted[Math.ceil(sorted.length * .95) - 1];
}

export async function measureEditors(browser, fixture, openCourse, launchActivity) {
  const measurements = [];
  for (const profile of profiles) {
    for (let trial = 0; trial < repeats; trial++) {
      const modes = trial % 2 ? ['codemirror', 'plain'] : ['plain', 'codemirror'];
      for (const mode of modes) {
        measurements.push(await measureLaunch(browser, fixture, openCourse, launchActivity, profile, mode));
      }
    }
  }
  const summary = profiles.flatMap(profile => ['plain', 'codemirror'].map(mode => {
    const selected = measurements.filter(row => row.profile === profile.name && row.mode === mode);
    const launchP95Ms = p95(selected.map(row => row.launchToEditMs));
    const keyP95Ms = p95(selected.flatMap(row => row.keysToPaintMs));
    const maxEncodedJavaScriptBytes = Math.max(...selected.map(row => row.encodedJavaScriptBytes));
    const maxTransferredJavaScriptBytes = Math.max(...selected.map(row => row.transferredJavaScriptBytes));
    return {
      profile: profile.name,
      mode,
      launches: selected.length,
      launchP95Ms,
      keyP95Ms,
      maxEncodedJavaScriptBytes,
      maxTransferredJavaScriptBytes,
      pass: launchP95Ms <= 3000 && keyP95Ms <= 100 && maxEncodedJavaScriptBytes <= 250 * 1024,
    };
  }));
  const report = { chromium: browser.version(), profiles, summary, measurements };
  await writeFile(join(fixture.editor_report, 'editor-benchmark.json'), JSON.stringify(report, null, 2) + '\n');
  for (const row of summary) {
    console.log(`${row.profile} ${row.mode}: p95 ${row.launchP95Ms.toFixed(0)} ms to edit, ${row.keyP95Ms.toFixed(0)} ms key to paint opportunity`);
  }
  assert.ok(summary.every(row => row.pass), 'modeled browser exceeded an editor latency limit');
}
