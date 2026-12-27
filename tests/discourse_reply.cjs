const assert = require("node:assert/strict");

module.exports = async function postReply(page, base, capture) {
  const postResponse = pattern => page.waitForResponse(r =>
    pattern.test(new URL(r.url()).pathname) && r.request().method() === "POST"
  );
  page.setDefaultTimeout(45000);
  await page.goto(new URL("/latest", base).href);
  await page.locator(".topic-list-item a.title").nth(2).waitFor();
  // Let the passkey challenge finish updating the session before password login.
  const challenge = page.waitForResponse(r =>
    new URL(r.url()).pathname === "/session/passkey/challenge.json"
  );
  await page.locator("button.login-button").first().click();
  await page.locator("#login-account-name").fill("squeal_member");
  await page.locator("#login-account-password").fill(process.env.SQUEAL_MEMBER_PASSWORD);
  await (await challenge).finished();
  const login = postResponse(/^\/session$/);
  const tracking = page.waitForResponse(r =>
    new URL(r.url()).pathname === "/u/squeal_member/private-message-topic-tracking-state"
  );
  await page.locator("#login-button").click();
  assert.equal((await login).status(), 200);
  await page.locator("#current-user").waitFor();

  assert.equal((await tracking).status(), 200);
  console.log("Private message tracking returned 200");
  const topic = page.locator(".topic-list-item[data-topic-id='10'] a.title");
  await topic.waitFor();
  const tag = page.locator(".topic-list-item[data-topic-id='10'] .discourse-tag[data-tag-name='basil']");
  await tag.first().waitFor();
  console.log("Verified basil on the signed-in topic list");
  const timing = postResponse(/^\/topics\/timings$/);
  await capture("login");
  await topic.click();
  await page.locator("article[data-post-id='13']").waitFor();
  assert.equal((await timing).status(), 200);
  console.log("Reading time update returned 200");
  await page.locator("#topic-footer-buttons .btn.create").first().click();
  const body = process.env.SQUEAL_REPLY_BODY;
  const editor = page.locator(".d-editor-input");
  await editor.click();
  await editor.pressSequentially(body, { delay: 12 });
  const sent = postResponse(/^\/posts(\.json)?$/);
  await page.locator("#reply-control button.create").click();
  const response = await sent;
  assert.equal(response.status(), 200);
  const payload = await response.json();
  const result = payload.post ?? payload;
  assert.equal(result.topic_id, 10);
  assert.equal(result.username, "squeal_member");
  assert.equal(result.post_number, 3);
  const reply = page.locator(`article[data-post-id="${result.id}"] .cooked`).getByText(body);
  await reply.waitFor();
  await editor.waitFor({ state: "hidden" });
  await page.reload({ waitUntil: "domcontentloaded" });
  await reply.waitFor();
  await reply.scrollIntoViewIfNeeded();
  await capture("reply");
  const search = await page.evaluate(async () => {
    const response = await fetch("/search/query.json?term=squea&type_filter=user", {
      headers: { "X-Requested-With": "XMLHttpRequest" },
    });
    if (!response.ok) throw new Error(`User search returned ${response.status}`);
    return response.json();
  });
  assert.ok(search.users.some(user => user.id === 2 && user.username === "squeal_member"));
  console.log("Verified signed-in prefix search for squeal_member");
  console.log("Verified reply", result.id, "on topic 10 after reload");
};
