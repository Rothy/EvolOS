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
| `EVENT_STEPS`, for what a click or a tick starts | 5 million steps, in most programs less than 0.1 seconds |
| `LOOK_STEPS`, for drawing a view once | 1 million steps |
| `MEMORY`, for all values of a machine | 6 MiB |
| Nested things in a program | 40, which needs up to 128 KiB of stack |
| Nested things in JSON | 100 |

Work that takes longer than one step costs more steps, such as copying a list. Running needs no stack for calls. Whoever reaches a limit gets a `Fault` that names the function and the line, and `try` cannot catch it. The values keep what was changed before, so whoever runs a program saves them first with `snapshot`.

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

The programs in `tests/cases` show results that a real engine wrote next to them. After changing one, run `node sdk/script/tests/record.mjs` and check what changed. `tests/random.rs` breaks programs at random. `ROUNDS=60000` lets it try more.
