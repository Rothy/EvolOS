// What models write often and what is easy to get wrong.
const suits = ["♠", "♥", "♦", "♣"];
const ranks = ["A", ...Array.from({ length: 9 }, (_, i) => String(i + 2)), "J", "Q", "K"];
const deck = suits.flatMap((suit, s) => ranks.map((rank, r) => ({ id: s * 13 + r, suit, rank, up: false })));
show(deck.length, deck[51], deck.filter(card => card.suit === "♥").map(card => card.rank).join(""));
const byId = Object.fromEntries(deck.map(card => [card.id, card]));
byId[3].up = true;
show(deck[3].up, Object.keys(byId).length);
let piles = Array.from({ length: 7 }, () => []);
for (let i = 0; i < 7; i++) for (let j = i; j < 7; j++) piles[j].push({ ...deck.pop(), up: i === j });
show(piles.map(pile => pile.length), piles[3].at(-1), deck.length);
const moved = piles[6].splice(-3);
piles[0].push(...moved);
piles = piles.map((pile, i) => (i === 0 ? pile.map(card => ({ ...card, up: true })) : pile));
show(piles[0].every(({ up }) => up), piles[6].length, piles[0].map(card => `${card.rank}${card.suit}`));
const board = Array(9).fill(null);
const lines = [[0, 1, 2], [3, 4, 5], [6, 7, 8], [0, 3, 6], [1, 4, 7], [2, 5, 8], [0, 4, 8], [2, 4, 6]];
const winner = cells => {
  for (const [a, b, c] of lines) if (cells[a] && cells[a] === cells[b] && cells[a] === cells[c]) return cells[a];
  return cells.every(Boolean) ? "draw" : null;
};
let turn = "X";
for (const place of [0, 1, 4, 2, 8]) { board[place] = turn; show(winner(board)); turn = turn === "X" ? "O" : "X"; }
const life = (cells, size) => cells.map((alive, at) => {
  let near = 0;
  for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) {
    if (!dx && !dy) continue;
    const x = (at % size) + dx, y = Math.floor(at / size) + dy;
    if (x >= 0 && y >= 0 && x < size && y < size) near += cells[y * size + x];
  }
  return near === 3 || (alive && near === 2) ? 1 : 0;
});
let cells = Array(25).fill(0);
[11, 12, 13].forEach(place => (cells[place] = 1));
cells = life(cells, 5);
show(cells.join(""), life(cells, 5).join(""));
const time = seconds => `${String(Math.floor(seconds / 60)).padStart(2, "0")}:${String(seconds % 60).padStart(2, "0")}`;
show(time(0), time(75), time(3599));
const move = { up: [0, -1], down: [0, 1] }["down"] ?? [0, 0];
show(move);
const quick = list => {
  if (list.length < 2) return list;
  const [middle, ...rest] = list;
  return [...quick(rest.filter(x => x < middle)), middle, ...quick(rest.filter(x => x >= middle))];
};
show(quick([5, 3, 8, 1, 9, 2, 7]));
const tasks = [{ text: "b", done: true, tags: ["x"] }, { text: "a", done: false, tags: [] }];
show(tasks.map(task => (task.text === "a" ? { ...task, done: !task.done, tags: [...task.tags, "new"] } : task)));
show(tasks.filter(task => !task.done).length, [...tasks].sort((a, b) => a.done - b.done).map(task => task.text));
let undo = [];
const save = () => undo.push(JSON.stringify({ tasks, turn }));
save(); tasks[0].text = "changed"; save();
show(undo.length, JSON.parse(undo.shift()).tasks[0].text, JSON.parse(undo.pop()).tasks[0].text);
const primes = [];
search: for (let n = 2; primes.length < 10; n++) { for (const p of primes) if (n % p === 0) continue search; primes.push(n); }
show(primes);
const calculate = text => {
  let at = 0;
  const number = () => {
    if (text[at] === "(") { at++; const inner = sum(); at++; return inner; }
    let digits = "";
    while (at < text.length && ((text[at] >= "0" && text[at] <= "9") || text[at] === ".")) digits += text[at++];
    return parseFloat(digits);
  };
  const product = () => {
    let value = number();
    while (text[at] === "*" || text[at] === "/") value = text[at++] === "*" ? value * number() : value / number();
    return value;
  };
  const sum = () => {
    let value = product();
    while (text[at] === "+" || text[at] === "-") value = text[at++] === "+" ? value + product() : value - product();
    return value;
  };
  return sum();
};
show(calculate("2+3*(4-1)/2"), calculate("10/4-1"), calculate("((7))"));
const permutations = list => (list.length ? list.flatMap((item, i) => permutations([...list.slice(0, i), ...list.slice(i + 1)]).map(rest => [item, ...rest])) : [[]]);
show(permutations([1, 2, 3]).map(one => one.join("")));
const queue = [[0, "start"]];
while (queue.length > 0) { const [depth, name] = queue.shift(); if (depth < 2) { queue.push([depth + 1, name + "l"], [depth + 1, name + "r"]); } else show(name); }
const color = (r, g, b) => "#" + [r, g, b].map(part => part.toString(16).padStart(2, "0")).join("");
show(color(255, 0, 16), parseInt("ff", 16), (0.5).toString(16));
const total = { sum: 0 };
[1, 2, 3].forEach(function (n) { total.sum += n; });
show(total.sum, `${[1, 2]}`, `${{}}`, `${null} ${undefined} ${true}`);
let k = 0;
const list = [0, 0, 0];
list[k++] = k; list[k++] += k; list[k] ||= "x";
show(list, k);
let order = "";
const log = (name, value) => { order += name; return value; };
log("a", {})[log("b", "key")] = log("c", 1);
log("d", 1) + log("e", 2) * log("f", 3);
show(order);
const lookup = { a: () => 1, b: { c: x => x * 2 } };
show(lookup["a"](), lookup.b["c"](4), (lookup.b.c)(5), [x => x + 1][0](1), (() => lookup)().a());
const text = "The quick brown fox";
show(text.split(" ").map(w => w.length), text.split("").reverse().join(""), [...text].filter(c => "aeiou".includes(c)).length);
show([3, 1, 2].sort().map((n, i, all) => n === all[i]), [["b", 2], ["a", 1]].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)));
const pick = (object, ...names) => Object.fromEntries(names.map(name => [name, object[name]]));
show(pick({ a: 1, b: 2, c: 3 }, "a", "c"));
const debounce = (run, n) => { let calls = 0; return (...all) => (++calls % n === 0 ? run(...all) : undefined); };
const third = debounce((a, b) => a + b, 3);
show(third(1, 2), third(1, 2), third(1, 2));
const compose = (...all) => start => all.reduce((value, step) => step(value), start);
show(compose(x => x + 1, x => x * 2, String)(3));
if (typeof window === "undefined" && typeof localStorage === "undefined") show("no page");
var a = 1; { var a = 2; } show(a);
function late() { return typeof soon; } const soon = 1; show(late());
const nested = { list: [{ items: [1, 2] }, { items: [3] }] };
const { list: [{ items: [, second] }, ...others] } = nested;
show(second, others);
for (const { items: [head] } of nested.list) show(head);
for (const [i, { items }] of nested.list.entries()) show(i, items.length);
nested.list[0].items[0]++; nested.list[1].items.length--; show(nested);
show([..."mississippi"].reduce((counts, c) => ({ ...counts, [c]: (counts[c] ?? 0) + 1 }), {}));
show([1, 2, 3, 4].reduce((acc, n) => { (n % 2 ? acc.odd : acc.even).push(n); return acc; }, { odd: [], even: [] }));
const wait = { left: 3 }; while (wait.left--) show(wait.left);
let i = 10; while (i --> 7); show(i);
show(((a, b = 2, { c, d = 4 } = { c: 3 }, ...[e, f = 6]) => [a, b, c, d, e, f])(1, undefined, undefined, 5));
const chunk = (all, size) => all.length ? [all.slice(0, size), ...chunk(all.slice(size), size)] : [];
show(chunk([1, 2, 3, 4, 5], 2), [...Array(3).keys()], [...Array(2)].map((_, n) => n));
show([1, 2, 3].indexOf("2"), ["10", 9, 1].sort(), [0.1, 0.2, 0.3].reduce((x, y) => x + y), [1, 2, 3].at(-4), Math.round(1.005 * 100) / 100);
