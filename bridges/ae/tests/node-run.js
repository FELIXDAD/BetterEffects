// node-run.js - run harness.js under node by providing the jsc shell functions it expects.
"use strict";
const fs = require("fs");
const path = require("path");
const vm = require("vm");

// es3-guard removes built-ins (including Function.bind) from the JSX runtime.
// Node still needs them to read files and report assertion failures.
process.chdir(__dirname);
const context = vm.createContext();
context.print = (s) => console.log(String(s));
context.readFile = (p) => fs.readFileSync(p, "utf8");
context.writeFile = (p, s) => fs.writeFileSync(p, s);
context.load = (p) => vm.runInContext(context.readFile(p), context, { filename: path.resolve(p) });
context.quit = (code) => process.exit(code);
// Parse without running, like jsc's checkSyntax.
context.checkSyntax = (p) => new vm.Script(context.readFile(p), { filename: path.resolve(p) });
const [file, ...rest] = process.argv.slice(2);
context.HARNESS_ARGS = rest;
context.load(file || "harness.js");
