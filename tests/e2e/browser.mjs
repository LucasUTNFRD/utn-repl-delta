import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { benchmarkDraft, measureEditors } from './editor-benchmark.mjs';
import { chromium } from 'playwright';

const fixture = JSON.parse(await readFile(process.argv[2], 'utf8'));
const stage = process.argv[3];
let checkpoint = 'opening browser';
let browser;

async function login(page, username) {
  checkpoint = `signing in as ${username}`;
  const origin = fixture.moodle_origin;
  await page.goto(`${origin}/login/index.php`, { waitUntil: 'domcontentloaded' });
  await page.locator('#username').fill(username);
  await page.locator('#password').fill(process.env.MOODLE_FIXTURE_PASSWORD);
  await page.getByRole('button', { name: 'Log in', exact: true }).click();
  await page.waitForURL(url => url.pathname !== '/login/index.php', { waitUntil: 'domcontentloaded' });
}

async function openCourse(page, username) {
  await login(page, username);
  checkpoint = `opening course as ${username}`;
  const response = await page.goto(`${fixture.moodle_origin}/course/view.php?id=${fixture.course}`, { waitUntil: 'domcontentloaded' });
  assert.equal(response.status(), 200);
}

async function launchActivity(page, username) {
  const context = page.context();
  const extraPages = [];
  const openedPage = extraPage => extraPages.push(extraPage);
  const loginPages = [];
  const requested = request => {
    const url = new URL(request.url());
    if (request.isNavigationRequest() && url.pathname === '/login/index.php') {
      loginPages.push(url.origin);
    }
  };
  context.on('page', openedPage);
  page.on('request', requested);
  try {
    checkpoint = `launching activity as ${username}`;
    const activity = page.locator(`[data-region="activity-card"][data-activityname="${fixture.activity}"]`);
    const [response, workspace] = await Promise.all([
      page.waitForResponse(response =>
        response.url() === `${fixture.tool_origin}/lti/launch` &&
        response.request().isNavigationRequest() &&
        response.frame() === page.mainFrame(),
      ),
      page.waitForResponse(response =>
        response.frame() === page.mainFrame() &&
        new URL(response.url()).origin === fixture.tool_origin &&
        new URL(response.url()).pathname === '/workspace' &&
        response.request().isNavigationRequest(),
      ),
      activity.locator('a.aalink').click(),
    ]);
    assert.equal(response.status(), 200);
    assert.equal(response.request().method(), 'POST');
    checkpoint = `waiting for workspace as ${username}`;
    await page.waitForURL(url => url.origin === fixture.tool_origin && url.pathname === '/workspace');
    assert.deepEqual(context.pages(), [page]);
    assert.equal(page.frames().length, 1);
    assert.equal(new URL(page.url()).origin, fixture.tool_origin);
    assert.deepEqual(loginPages, []);
    assert.equal(extraPages.length, 0, 'no new tab opened');
    console.log(`${username}: same-tab top-level cross-site POST accepted, no extra login`);
    return workspace;
  } finally {
    context.off('page', openedPage);
    page.off('request', requested);
  }
}

async function withActor(username, check) {
  const context = await browser.newContext();
  context.setDefaultTimeout(60_000);
  try {
    const page = await context.newPage();
    await openCourse(page, username);
    const workspace = await launchActivity(page, username);
    await check(page, workspace);
  } finally {
    await context.close();
  }
}

const starter = 'a, b = map(int, input().split())\n';
const saved = `${starter}print(a + b)\n`;

async function snapshot(page, filename) {
  if (fixture.editor_report) {
    await page.screenshot({ path: join(fixture.editor_report, `${filename}.png`), fullPage: true });
  }
}

async function publish() {
  await withActor('instructor', async page => {
    checkpoint = 'reviewing and publishing the operator fixture';
    await page.getByRole('heading', { name: 'Sum two integers', exact: true }).waitFor();
    const publish = page.getByRole('button', { name: 'Publish exercise', exact: true });
    await publish.waitFor();
    await snapshot(page, 'instructor-ready');
    await publish.click();
    await page.getByText('This exercise is published to this Moodle activity.', { exact: true }).waitFor();
    await snapshot(page, 'instructor-published');
    console.log('instructor published the operator-reviewed fixture');
  });
}

async function editAndRecover() {
  await withActor('reader', async (page, workspace) => {
    checkpoint = 'opening the published learner exercise';
    assert.equal(workspace.status(), 200);
    assert.doesNotMatch(await workspace.text(), /71432569 -81600437|-10167868/);
    await page.getByRole('heading', { name: 'Sum two integers', exact: true }).waitFor();
    assert.equal(await page.getByText('Expected output', { exact: true }).count(), 1);
    const textarea = page.locator('textarea[name="source"]');
    const source = page.locator('.cm-content').and(page.getByRole('textbox', { name: 'Python source' }));
    const toggle = page.locator('[data-editor-toggle]');
    const status = page.getByRole('status');
    const save = page.getByRole('button', { name: 'Save draft' });
    await source.waitFor();
    assert.equal(await textarea.inputValue(), starter);
    checkpoint = 'editing and saving by keyboard';
    await page.getByRole('link', { name: 'Skip to source editor' }).focus();
    await page.keyboard.press('Enter');
    await page.keyboard.press('Tab');
    assert.equal(await source.evaluate(element => element === document.activeElement), true);
    await page.keyboard.press('Control+End');
    await page.keyboard.type('print(a + b)');
    await page.keyboard.press('Enter');
    await page.keyboard.press('Control+S');
    await status.filter({ hasText: /^Draft saved\.$/ }).waitFor();
    await page.keyboard.press('Tab');
    assert.equal(await save.evaluate(element => element === document.activeElement), true);
    await snapshot(page, 'learner-workspace');
    await page.reload();
    await source.waitFor();
    assert.equal(await textarea.inputValue(), saved);

    checkpoint = 'switching between CodeMirror and plain text';
    await toggle.click();
    await textarea.waitFor();
    assert.equal(await textarea.inputValue(), saved);
    await page.keyboard.press('Control+End');
    await page.keyboard.type('# next');
    await toggle.click();
    await source.waitFor();
    assert.equal(await textarea.inputValue(), `${saved}# next`);

    checkpoint = 'preserving edits when a save response is unavailable';
    const draft = `${fixture.tool_origin}/draft`;
    await page.route(draft, route => route.abort(), { times: 1 });
    await save.click();
    await status.filter({ hasText: 'Could not confirm the save.' }).waitFor();
    assert.equal(await textarea.inputValue(), `${saved}# next`);

    checkpoint = 'preserving edits after a competing save';
    const other = await page.context().newPage();
    await other.goto(`${fixture.tool_origin}/workspace?editor=plain`);
    const otherSource = other.getByRole('textbox', { name: 'Python source' });
    await otherSource.fill(saved);
    await other.getByRole('button', { name: 'Save draft' }).click();
    await other.getByRole('status').filter({ hasText: /^Draft saved\.$/ }).waitFor();
    await other.close();
    await save.click();
    await status.filter({ hasText: 'A newer draft was saved.' }).waitFor();
    assert.equal(await textarea.inputValue(), `${saved}# next`);
    console.log('reader edited by keyboard, saved, reloaded, switched editors and kept unsaved edits across network error and stale save');
  });
  await withActor('reader', async page => {
    checkpoint = 'recovering a draft after a fresh Moodle launch';
    const source = page.locator('textarea[name="source"]');
    await source.waitFor({ state: 'attached' });
    assert.equal(await source.inputValue(), saved);
  });
}

async function editWithoutJavaScript() {
  await withActor('writer', async page => {
    checkpoint = 'verifying learner isolation and native form saving';
    const state = await page.context().storageState();
    const context = await browser.newContext({ javaScriptEnabled: false, storageState: state });
    try {
      const plain = await context.newPage();
      await plain.goto(`${fixture.tool_origin}/workspace`);
      const source = plain.getByRole('textbox', { name: 'Python source' });
      assert.equal(await source.inputValue(), starter);
      assert.equal(await plain.locator('.cm-editor').count(), 0);
      await source.fill(`${starter}# independent learner\n`);
      const response = plain.waitForResponse(response => response.request().method() === 'POST' &&
        new URL(response.url()).pathname === '/draft');
      await plain.getByRole('button', { name: 'Save draft' }).click();
      assert.equal((await response).status(), 303);
      await plain.waitForURL(`${fixture.tool_origin}/workspace`);
      await plain.reload();
      assert.equal(await source.inputValue(), `${starter}# independent learner\n`);
      await snapshot(plain, 'learner-no-javascript');
    } finally {
      await context.close();
    }
    console.log('writer saw their own starter and saved and recovered from a native form with JavaScript disabled');
  });
}

async function gradebook() {
  const context = await browser.newContext();
  context.setDefaultTimeout(60_000);
  try {
    const page = await context.newPage();
    await login(page, 'instructor');
    checkpoint = 'opening instructor gradebook';
    await page.goto(`${fixture.moodle_origin}/grade/report/grader/index.php?id=${fixture.course}`, { waitUntil: 'domcontentloaded' });
    const table = page.locator('#user-grades');
    await table.waitFor();
    const header = table.getByRole('columnheader').filter({ hasText: fixture.activity });
    assert.equal(await header.count(), 1, 'expected one activity grade column');
    const item = await header.getAttribute('data-itemid');
    assert.match(item ?? '', /^\d+$/, 'grade header declares its item ID');
    for (const [actor, learner] of [['reader', 'Rae Reader'], ['writer', 'Will Writer']]) {
      const row = table.locator(`tr.userrow[data-uid="${fixture.users[actor]}"]`);
      assert.equal(await row.count(), 1, `expected one gradebook row for ${learner}`);
      const displayName = (await row.locator('a.username').innerText()).replace(/\s+/g, ' ').trim();
      assert.ok(displayName.includes(learner), `expected visible Moodle learner name ${learner}`);
      const grade = row.locator(`td[data-itemid="${item}"] .gradevalue`);
      assert.equal(await grade.count(), 1, `expected one graded cell for ${learner}`);
      assert.match((await grade.innerText()).trim(), /^95(?:\.0+)?$/, `expected visible grade of 95 for ${learner}`);
    }
    console.log('instructor gradebook: one activity column, Rae Reader 95, Will Writer 95');
  } finally {
    await context.close();
  }
}

try {
  browser = await chromium.launch({
    channel: 'chromium',
    env: { PATH: process.env.PATH, HOME: fixture.browser_home },
  });
  console.log(`Chromium ${browser.version()}`);
  if (stage === 'launch') {
    for (const username of ['reader', 'writer']) {
      await withActor(username, async (_page, workspace) => assert.equal(workspace.status(), 403));
    }
  } else if (stage === 'gradebook') {
    await gradebook();
  } else if (stage === 'editor') {
    await publish();
    await editAndRecover();
    await editWithoutJavaScript();
  } else {
    assert.equal(stage, 'editor-benchmark');
    await withActor('reader', async page => {
      checkpoint = 'saving the 10 KiB benchmark draft';
      assert.equal(Buffer.byteLength(benchmarkDraft), 10 * 1024);
      await page.locator('.cm-content').waitFor();
      await page.getByRole('button', { name: 'Use plain text editor', exact: true }).click();
      await page.getByRole('textbox', { name: 'Python source' }).fill(benchmarkDraft);
      await page.getByRole('button', { name: 'Save draft', exact: true }).click();
      await page.getByRole('status').filter({ hasText: /^Draft saved\.$/ }).waitFor();
    });
    await measureEditors(browser, fixture, openCourse, launchActivity);
  }
} catch (error) {
  // Playwright's raw errors can include OIDC query parameters.
  if (error.code === 'ERR_ASSERTION') console.error('Browser assertion failed:', error.message.split('\n')[0]);
  else {
    const calls = error.stack?.match(/(?:browser|editor-benchmark)\.mjs:\d+:\d+/g) ?? [];
    console.error(`Browser check failed while ${checkpoint} (${error.name})`, calls.join(', '));
  }
  process.exitCode = 1;
} finally {
  await browser?.close();
}
