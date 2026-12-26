# The language of processes

Runs the programs of a [view in parts](../parts/README.md). It is a part of JavaScript, written in Rust, without the standard library and without a way to the outside.

| Known | Not known |
|---|---|
| `let`, `const`, `var`, functions, arrow functions, closures, default and rest parameters | `class`, `new` except `Set`, `Map` and `Array`, `this`, `async`, `import`, generators |
| `if`, `for`, `for of`, `for in`, `while`, `do`, `switch`, `break`, `continue`, `return` | Labels, `with`, `eval` |
| `try`, `catch`, `finally`, `throw` | |
| Texts, template strings, numbers, lists, objects, spread, destructuring, `?.`, `??`, `**`, `typeof`, `in` | Regular expressions, symbols, big numbers, dates |
| `Math`, `JSON`, `Object`, `Array`, `String`, `Number`, `Boolean`, `parseInt`, `parseFloat`, `isNaN`, `structuredClone` | `window`, `document`, `fetch`, `setTimeout` |

It behaves like JavaScript where it knows something. The tests hold results of a real engine. What it does not know is refused when the program is read, with the line and what to use instead.

## Limits

Every run has a limit of steps, memory and depth. Whoever reaches one gets a message that names the function and the line. The values keep what was changed before, so whoever runs a program saves them first with `snapshot`.
