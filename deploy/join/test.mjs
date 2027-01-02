// Run with node --test deploy/join/test.mjs. No browser or network.
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";

function page(hash, language = "zh-CN") {
  const script = readFileSync(new URL("./join.js", import.meta.url), "utf8");
  const elements = Object.fromEntries(["title", "hint", "install", "open"].map(k => [k, {}]));
  const attempts = [];
  runInNewContext(script, {
    document: {
      documentElement: {},
      getElementById: name => elements[name],
    },
    location: { hash, assign: url => attempts.push(url) },
    navigator: { language },
  });
  return { elements, attempts };
}

test("only the custom protocol gets the fragment", () => {
  const fragment = "#v=1&project=film&fp=" + "a".repeat(64) +
    "&ticket=" + "b".repeat(64) + "&via=192.168.10.8:7341";
  const { elements, attempts } = page(fragment);
  assert.deepEqual(attempts, ["bae://join" + fragment]);
  assert.equal(elements.open.href, attempts[0]);
  const ipv6 = fragment.replace("192.168.10.8", "%5Bfd00::4%5D");
  assert.deepEqual(page(ipv6).attempts, ["bae://join" + ipv6]);
  assert.equal(elements.install.href, undefined);
  assert.match(elements.hint.textContent, /先装 BAE/);
  assert.match(page(fragment, "en-US").elements.hint.textContent, /Install BAE/);
});
test("reject malformed links without navigation", () => {
  for (const hash of ["", "#v=1&next=https://example.com", "#v=1&project=" + "x".repeat(1500)]) {
    assert.equal(page(hash).attempts.length, 0);
  }
});
