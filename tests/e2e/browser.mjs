import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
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

async function launch(username) {
  const context = await browser.newContext();
  context.setDefaultTimeout(60_000);
  try {
    const page = await context.newPage();
    await login(page, username);
    checkpoint = `opening course as ${username}`;
    const courseResponse = await page.goto(`${fixture.moodle_origin}/course/view.php?id=${fixture.course}`, { waitUntil: 'domcontentloaded' });
    assert.equal(courseResponse.status(), 200);
    const extraPages = [];
    context.on('page', extraPage => extraPages.push(extraPage));
    const loginPages = [];
    page.on('request', request => {
      const url = new URL(request.url());
      if (request.isNavigationRequest() && url.pathname === '/login/index.php') {
        loginPages.push(url.origin);
      }
    });
    checkpoint = `launching activity as ${username}`;
    const activity = page.locator(`[data-region="activity-card"][data-activityname="${fixture.activity}"]`);
    const [response] = await Promise.all([
      page.waitForResponse(response =>
        response.url() === `${fixture.tool_origin}/lti/launch` &&
        response.request().isNavigationRequest() &&
        response.frame() === page.mainFrame(),
      ),
      activity.locator('a.aalink').click(),
    ]);
    assert.equal(response.status(), 200);
    assert.equal(response.request().method(), 'POST');
    await page.getByText('LTI launch accepted.', { exact: true }).waitFor();
    assert.deepEqual(context.pages(), [page]);
    assert.equal(page.frames().length, 1);
    assert.equal(new URL(page.url()).origin, fixture.tool_origin);
    assert.deepEqual(loginPages, []);
    assert.equal(extraPages.length, 0, 'no new tab opened');
    assert.equal(await page.locator('#seb-page-hashes').textContent(), 'Safe Exam Browser page hashes unavailable.');
  } finally {
    await context.close();
  }
  console.log(`${username}: same-tab top-level cross-site POST accepted, no extra login`);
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
    await launch('reader');
    await launch('writer');
  } else {
    assert.equal(stage, 'gradebook');
    await gradebook();
  }
} catch (error) {
  // Playwright's raw errors can include OIDC query parameters.
  if (error.code === 'ERR_ASSERTION') console.error('Browser assertion failed:', error.message.split('\n')[0]);
  else console.error(`Browser check failed while ${checkpoint} (${error.name})`);
  process.exitCode = 1;
} finally {
  await browser?.close();
}
