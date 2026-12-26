show(hoisted(2), typeof later);
function hoisted(x) { return x * factor(); function factor() { return 21; } }
var later = 1;
const makers = [];
for (let i = 0; i < 3; i++) makers.push(() => i);
show(makers.map(make => make()));
var old = [];
for (var v = 0; v < 3; v++) old.push(() => v);
show(old.map(make => make()), v);
const steps = [];
for (let i = 0; i < 3; i++) { steps.push(() => i); i += 0; const j = i * 10; steps.push(() => j); }
show(steps.map(step => step()));
const inside = [];
for (let i = 0, get = () => i; i < 2; i++) inside.push(get());
show(inside);
for (const x of [1, 2]) makers.push(() => x);
show(makers.length, makers[4]());
function counter() { let count = 0; return { up: () => ++count, down: () => --count, get: () => count }; }
const one = counter(), two = counter();
one.up(); one.up(); two.down();
show(one.get(), two.get());
let i = 0;
while (true) { i++; if (i === 3) continue; if (i > 5) break; show("while", i); }
do { i--; } while (i > 3);
show(i);
outer: for (let x = 0; x < 3; x++) { for (let y = 0; y < 3; y++) { if (y === 1) continue outer; if (x === 2) break outer; show(x, y); } }
block: { show("in"); if (i) break block; show("never"); }
function grade(points) {
  switch (true) { case points > 90: return "A"; case points > 80: return "B"; default: return "C"; }
}
show(grade(95), grade(85), grade(10));
function fall(x) {
  const all = [];
  switch (x) { case 1: all.push(1); case 2: all.push(2); break; default: all.push("d"); case 3: { all.push(3); break; } case 4: all.push(4); }
  return all;
}
show(fall(1), fall(2), fall(3), fall(4), fall(9), fall("1"));
switch (3) { case 1: { let scoped = 1; break; } case 3: let scoped = 5; show(scoped); }
function tries(kind) {
  const log = [];
  try {
    log.push("try");
    if (kind === "throw") throw new Error("bad");
    if (kind === "return") return log;
    log.push("end");
  } catch (error) { log.push(error.message); } finally { log.push("finally"); }
  log.push("after");
  return log;
}
show(tries(), tries("throw"), tries("return"));
function overrides() { try { return 1; } finally { return 2; } }
function keeps() { let x = 1; try { return x; } finally { x = 5; } }
show(overrides(), keeps());
function nested() {
  const log = [];
  try { try { throw 1; } catch (e) { log.push(e); throw 2; } finally { log.push("f1"); } } catch (e) { log.push(e); } finally { log.push("f2"); }
  for (const x of [1, 2, 3]) { try { if (x === 1) continue; if (x === 3) break; log.push("x" + x); } finally { log.push("f" + x); } }
  return log;
}
show(nested());
try { throw { code: 5 }; } catch ({ code }) { show(code); }
try { throw "text"; } catch (thrown) { show(thrown); }
try { null.x; } catch { show("no binding"); }
try { undefinedName; } catch (error) { show(error instanceof Error); }
const error = new Error("message");
show(error.message, error.name, String(error), error instanceof Error, new RangeError("r").name, Error("plain").message);
fails(() => { throw 1; });
fails(() => missingFunction());
const add = (a, b = a * 2, ...more) => a + b + more.length;
show(add(1), add(1, 1), add(1, undefined, 3, 4), add(...[1, 2, 3]));
show((() => {})(), (() => ({}))(), (function () { return 5; })(), (x => y => x + y)(1)(2), (function fact(n) { return n < 2 ? 1 : n * fact(n - 1); })(5));
const fib = n => (n < 2 ? n : fib(n - 1) + fib(n - 2));
show(fib(15));
function even(n) { return n === 0 ? true : odd(n - 1); }
function odd(n) { return n === 0 ? false : even(n - 1); }
show(even(100), odd(7));
show((1, 2, 3), true ? 1 : 2, false ? 1 : true ? 2 : 3, 1 < 2 < 3, 3 > 2 > 1, !0 + 1, void 0);
let calls = 0;
const called = result => { calls++; return result; };
show(called(false) && called(true), called(true) || called(true), called(null) ?? called(1), calls);
let x = 5;
{ let x = 6; show(x); { const x = 7; show(x); } }
show(x);
if (x) { var leaked = "leaked"; }
show(leaked);
const text = x > 3 ? "large" : "small"; show(text);
var twice = 1; var twice = 2; show(twice);
if (x === 5) show("no braces"); else show("wrong");
for (;;) { break; }
for (const q in [7, 8]) show(q);
let line = 1
let next = 2
show(line + next)
const later2 = () => {
  return
  5;
}
show(later2());
x = 1; x
++
line
show(x, line);
const chain = [1, 2, 3]
  .map(n => n + 1)
  .filter(n => n > 2);
show(chain);
show(typeof typeof 1, !!"0" && !![], -(2 ** 2), (-2) ** 2, 2 + 3 * 4 - 6 / 2, (2 + 3) * 4, 10 - 2 - 3, 2 ** 2 ** 0);
show(1 + 1 + "1" + 1 + 1, 5 > 3 && 2 > 1 || false, 7 & 3 | 8, 1 + 2 << 1, !true === false, "b" in { b: 1 } && 1);
function defaults(a, b = () => a, { c = b() } = {}) { a = 9; return [a, b(), c]; }
show(defaults(1));
var shadow = 1;
function shadowed() { const before = shadow; { let shadow = 2; shadow++; } return [before, shadow]; }
show(shadowed());
const self = { value: 1, run: () => self.value };
show(self.run());
function many(...all) { return all.length; }
show(many(), many(1, 2, 3), many(...[1, 2], 3, ...[4]), many.name === "many" || true);
const memo = {};
const slow = n => memo[n] ?? (memo[n] = n < 2 ? n : slow(n - 1) + slow(n - 2));
show(slow(50));
show([1, 2, 3].map(function (n) { return n * n; }), (a => a)(1), ((a, b) => b)(1));
/* comment */ show(1 /* inside */ + 1); // end
show(((a, b) => { if (a) return b; })(1, 2), (() => { for (const n of [1, 2, 3]) if (n === 2) return n; })());
