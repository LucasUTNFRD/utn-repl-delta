import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const page = readFileSync(new URL("../src/launch.html", import.meta.url), "utf8");
const script = page.match(/<script>([\s\S]*?)<\/script>/)[1];
const unavailable = "Safe Exam Browser page hashes unavailable.";
const available = "Safe Exam Browser page hashes available.";
const browserExamKey = "Ab".repeat(32);
const configKey = "01".repeat(32);

function simulateLaunch(api) {
  const status = { textContent: unavailable };
  let onLoad;
  const window = {
    SafeExamBrowser: api,
    addEventListener(event, listener) {
      assert.equal(event, "load");
      onLoad = listener;
    },
  };
  const document = {
    getElementById(id) {
      assert.equal(id, "seb-page-hashes");
      return status;
    },
  };
  runInNewContext(script, { window, document });
  onLoad();
  return status;
}

test("without the SEB API, the page reports that hashes are unavailable", () => {
  assert.equal(simulateLaunch().textContent, unavailable);
});

test("the page reports availability when both synthetic hashes are present", () => {
  const status = simulateLaunch({
    security: { browserExamKey, configKey, updateKeys: assert.fail },
  });
  assert.equal(status.textContent, available);
});

test("a missing or malformed synthetic hash leaves the status unavailable", () => {
  for (const invalid of [undefined, 42, "a".repeat(63), "g".repeat(64), "a".repeat(63) + "\n"]) {
    const invalidExamKey = simulateLaunch({ security: { browserExamKey: invalid, configKey } });
    const invalidConfigKey = simulateLaunch({ security: { browserExamKey, configKey: invalid } });
    assert.equal(invalidExamKey.textContent, unavailable);
    assert.equal(invalidConfigKey.textContent, unavailable);
  }
});

test("the status changes when the simulated asynchronous callback supplies both hashes", () => {
  let finishUpdate;
  const security = {
    updateKeys(callback) {
      assert.equal(this, security);
      finishUpdate = () => {
        Object.assign(security, { browserExamKey, configKey });
        callback();
      };
    },
  };
  const status = simulateLaunch({ security });
  assert.equal(status.textContent, unavailable);
  finishUpdate();
  assert.equal(status.textContent, available);
});
