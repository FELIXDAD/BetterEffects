// One self-contained CEP page. Replace only the WebView transport.
const fs = require("node:fs"), vm = require("node:vm"), assert = require("node:assert/strict");
const dir = process.env.RUNNER_TEMP + "/results/";
let evalMessage;
class Request {
  open() {}
  send(body) { evalMessage = JSON.parse(body); }
}
const ctx = { XMLHttpRequest: Request, setTimeout, BAE_CONSTANTS: {extensionId: "test.labels"},
  document: { addEventListener() {} }, addEventListener() {} };
ctx.window = ctx;
vm.runInNewContext(fs.readFileSync("crates/bae-cep/src/bridge.js", "utf8"), ctx);
const script = `(function () {
    var p = app.preferences, f = PREFType.PREF_Type_MACHINE_INDEPENDENT;
    var ready = 0, fallback = 0;
    for (var i=1; i<=16; ++i) {
        var c = p.getPrefAsString("Label Preference Color Section 5", "Label Color ID 2 # "+i, f);
        if (!c.length) fallback++;
        if (p.getPrefAsString("Label Preference Text Section 7", "Label Text ID 2 # "+i, f)) ready++;
    }
    return "ready="+ready+" fallback="+fallback;
})()`;
let calls = 0, output;
ctx.__adobe_cep__.evalScript(script, result => {calls++;output=result;});
assert.equal(evalMessage.op, "eval");
if (process.argv[2] === "post") {
  fs.writeFileSync(dir+"request.json", JSON.stringify(evalMessage));
} else {
  const report = JSON.parse(fs.readFileSync(dir+"response.json","utf8"));
  ctx.__bae_cep.reply(evalMessage.id, report.error ? "EvalScript error." : report.result);
  console.log("LABEL_PANEL", process.argv[2], calls, output, report.error || "");
  assert.equal(calls, 1);
  assert.equal(output, process.argv[2]==="before" ? "EvalScript error." : "ready=16 fallback=16");
}
