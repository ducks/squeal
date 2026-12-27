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
  console.log("Verified reply", result.id, "on topic 10 after reload");
  const search = (term, type) => page.evaluate(async ([term, type]) => {
    const query = new URLSearchParams({ term, type_filter: type });
    const response = await fetch(`/search/query.json?${query}`, {
      headers: { "X-Requested-With": "XMLHttpRequest" },
    });
    if (!response.ok) throw new Error(`${type} search returned ${response.status}`);
    return response.json();
  }, [term, type]);
  const members = await search("squea", "user");
  assert.ok(members.users.some(user => user.id === 2 && user.username === "squeal_member"));
  console.log("Verified signed-in prefix search for squeal_member");
  const garden = await search("garden", "topic");
  assert.deepEqual(garden.posts.map(post => post.topic_id), [10, 9]);
  const shade = await search("shade", "topic");
  assert.ok(shade.posts.some(post => post.id === result.id && post.topic_id === 10));
  console.log("Verified grouped garden results and found the new reply by body text");
  const accented = await search("café-style", "topic");
  assert.ok(accented.posts.some(post => post.id === result.id));
  console.log("Found the new reply by accented compound");
  const both = await search("row second", "topic");
  assert.ok(both.posts.some(post => post.id === result.id));
  const reversed = await search('"row second"', "topic");
  assert.deepEqual(reversed.posts, []);
  console.log("Verified unordered search and rejected a reversed quoted phrase");
  const url = new URL("/search", base);
  url.searchParams.set("q", '"second row"');
  const results = await page.goto(url.href);
  assert.equal(results.status(), 200);
  const hit = page.locator(".fps-topic[data-topic-id='10']");
  await hit.locator(".blurb").filter({ hasText: body }).waitFor();
  assert.match(await hit.locator(".search-link").getAttribute("href"), /\/10\/3$/);
  await capture("search");
  await hit.locator(".search-link").click();
  await reply.waitFor();
  console.log("Opened reply", result.id, "from signed-in search results");
};
