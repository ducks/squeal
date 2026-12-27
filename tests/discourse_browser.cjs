// Run against the disposable synthetic forum with Playwright on NODE_PATH.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require("playwright");

async function main() {
  const base = new URL(process.argv[2]);
  assert.equal(base.protocol, "http:");
  assert.ok(["localhost", "127.0.0.1"].includes(base.hostname));
  const output = process.argv[3];
  if (output) fs.mkdirSync(output, { recursive: true });
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
  try {
    const page = await browser.newPage({
      viewport: { width: 1300, height: 900 },
      serviceWorkers: "block",
    });
    page.setDefaultTimeout(20000);
    const failures = [];
    await page.route("**/*", route =>
      new URL(route.request().url()).origin === base.origin ? route.continue() : route.abort()
    );
    page.on("pageerror", error => failures.push(error.message));
    page.on("requestfailed", request => {
      if (request.failure()?.errorText !== "net::ERR_ABORTED") failures.push(request.url());
    });
    const missingIcon = "/uploads/default/optimized/1X/_b68166f4bb46bfd2d40d915426ff6a39607e4ea_2_32x32.png";
    page.on("response", response => {
      if (response.status() >= 400) {
        const resource = new URL(response.url()).pathname;
        if (response.status() === 404 && resource === missingIcon) {
          console.warn("Missing fixture upload", resource);
        } else {
          failures.push(response.status() + " " + resource);
        }
      }
    });
    async function capture(name) {
      if (output) await page.screenshot({ path: path.join(output, name + ".png") });
    }

    if (process.env.SQUEAL_PROBE_NONCE) {
      await require("./discourse_reply.cjs")(page, base, capture);
      const known = new Set([
        "500 /u/squeal_member/private-message-topic-tracking-state",
        "500 /topics/timings",
      ]);
      const unexpected = failures.filter(failure => {
        if (known.has(failure) || /^503 \/letter_avatar_proxy\//.test(failure) ||
            /^http:\/\/localhost:\d+\/fonts\/InterVariable\.woff2/.test(failure)) {
          console.warn("Browser diagnostic", failure);
          return false;
        }
        return true;
      });
      assert.deepEqual(unexpected, []);
      return;
    }

    const expected = [[5, [6]], [10, [12, 13]], [8, [9, 10]]];
    for (const [index, [topic, posts]] of expected.entries()) {
      const latest = await page.goto(new URL("/latest", base).href, { waitUntil: "domcontentloaded" });
      assert.equal(latest.status(), 200);
      const links = page.locator(".topic-list-item a.title");
      await links.nth(2).waitFor();
      const ids = await links.evaluateAll(items =>
        items.map(item => Number(new URL(item.href).pathname.split("/").pop()))
      );
      assert.deepEqual(ids, expected.map(([id]) => id));
      if (index === 0) {
        await page.evaluate(() => document.fonts.ready.then(() => true));
        await capture("latest");
      }
      await links.nth(index).click();
      await page.locator("article .cooked").nth(posts.length - 1).waitFor();
      assert.equal(Number(new URL(page.url()).pathname.split("/").pop()), topic);
      const actual = await page.locator("article[data-post-id]").evaluateAll(items =>
        items.map(item => [Number(item.dataset.postId), !!item.querySelector(".cooked")?.innerText.trim()])
      );
      assert.deepEqual(actual, posts.map(id => [id, true]));
      console.log("Rendered topic", topic, "with posts", posts);
      await capture("topic-" + topic);
    }
    assert.deepEqual(failures, []);
  } finally {
    await browser.close();
  }
}

main().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
