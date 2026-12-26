# The language of processes

Runs the programs of a [view in parts](../parts/README.md) and of a [driver](../../drivers/README.md#a-driver-as-a-program). It is a part of JavaScript, written in Rust, without the standard library and without a way to the outside.

| Known | Not known |
|---|---|
| `let`, `const`, `var`, functions, arrow functions, closures, default and rest parameters | `class`, `this`, `async`, `import`, generators |
| `if`, `for`, `for of`, `for in`, `while`, `do`, `switch`, `break`, `continue`, `return`, labels | `with`, `eval` |
| `try`, `catch`, `finally`, `throw`, `new Error` | Kinds of errors: a caught mistake is always an `Error` |
| Texts, template strings, numbers, lists, objects, spread, destructuring, `?.`, `??`, `**`, `typeof`, `in`, `instanceof` | Regular expressions, symbols, big numbers, dates |
| `Set`, `Map`, `Math`, `JSON`, `Object`, `Array`, `String`, `Number`, `Boolean`, `parseInt`, `parseFloat`, `isNaN`, `structuredClone` | `window`, `document`, `fetch`, `setTimeout` |

What it does not know is refused when the program is read, with the line and what to use instead. Names from outside are not refused here: `Program::names` lists them, and `instead_of` knows what to say about those of browsers.

## Using it

`Program::read` reads the processes and knows their parts: name, parameters, comment, line, text and the names they use. `Expression::read` reads a calculation, `Statements::read` what an event does. Both take the names of the locals, such as the row of a repetition.

A `Machine` keeps the values of one view. It calculates with `value`, runs with `run`, writes to a place such as `task.done` with `set`, and asks its `Host` for abilities and the seed of the random numbers. If a host is strict, a mistake in one of its abilities ends the program, and `try` cannot catch it. `snapshot`, `changed` and `restore` belong to one machine. They hold the values and the variables outside of functions, but not the variables that a closure keeps for itself.

`json` reads JSON with the lines, also with the usual mistakes of models, and writes it.

## Limits

| Limit | Size |
|---|---|
| `EVENT_STEPS`, for what a click or a tick starts | 30 million steps, in most programs less than 0.4 seconds. The search of a chess program takes 9 to 14 million |
| `LOOK_STEPS`, for drawing a view once | 5 million steps |
| `MEMORY`, for all values of a machine | 6 MiB, about 32,000 small objects. `Host::memory` can choose another size |
| Nested things in a program | 40, which needs up to 128 KiB of stack |
| Nested things in JSON | 100 |

Running needs no stack for calls. Whoever reaches a limit gets a `Fault` that names the function and the line, and `try` cannot catch it. The values keep what was changed before, so whoever runs a program saves them first with `snapshot`.

The chat has 48 MiB. Four open views and the snapshot of one of them can take 30 MiB of it, the letters and pictures about 12 MiB. That is why a view gets no more than 6 MiB.

### What costs steps

One step is about 10 nanoseconds. Everything that depends on the size of a text, a list or an object costs more steps, and is paid before it begins, so that no single call can take long:

| Work | Steps |
|---|---|
| Copying or comparing a text | 1 for 64 bytes |
| Searching in a text, writing it as JSON | 1 for 16 bytes |
| Using a new text as a name | 1 for 8 bytes |
| Reading a number | 1 for 4 bytes |
| Reading JSON | 1 for each byte |
| Copying a list | 1 for 4 values |
| A new text, list or object | about 4 |

A new built-in function calls `Limits::charge` for its work and `Limits::room`, `items`, `letters` or `pairs` for its result before it makes it. Work that only shows while it is done, such as keys that get in each other's way, waits in the heap for the next payment. `Limits::within` ends a text that gets too long while it is written.

`cargo run --release --target <host> -p evolos-script --example speed` measures how long programs take.

## Other than in JavaScript

- Texts consist of characters, not of UTF-16 units. `"😀".length` is 1, and texts are sorted by characters.
- Reading a variable before its `let` gives `undefined`.
- `card.name` of something that only is a method, such as `list.push` without a call, gives `undefined`.
- Writing to something frozen does nothing. Methods that change a frozen list fail.
- `entries`, `keys` and `values` of a `Map` or `Set` give lists.
- `toLocaleString` knows English and German numbers, but no currencies.
- `JSON.parse` takes only a text. The second argument of `JSON.stringify` is a list of names or nothing.
- `console` does nothing.

## Tests

The programs in `tests/cases` show results that a real engine wrote next to them. After changing one, run `node sdk/script/tests/record.mjs` and check what changed. `tests/random.rs` breaks programs at random. `ROUNDS=60000` lets it try more. `tests/work.rs` calls the built-in functions and operators at random with huge texts, lists and objects, and fails if one takes much longer than its steps or more memory than the limit. `SEED=5 ROUNDS=9000` lets it try others and more.
