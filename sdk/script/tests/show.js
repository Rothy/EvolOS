// Goes before every case, so both engines write their results the same way.
function show(...values) {
  out.push(values.map(value => written(value)).join(" | "));
}

function written(value) {
  if (value === undefined) return "undefined";
  if (value === null) return "null";
  if (typeof value === "number") return Object.is(value, -0) ? "-0" : String(value);
  if (typeof value === "string") return JSON.stringify(value);
  if (typeof value === "function") return "function";
  if (Array.isArray(value)) return "[" + Array.from(value, item => written(item)).join(", ") + "]";
  if (value instanceof Map) {
    return "Map{" + [...value].map(([key, item]) => written(key) + " => " + written(item)).join(", ") + "}";
  }
  if (value instanceof Set) return "Set{" + [...value].map(item => written(item)).join(", ") + "}";
  if (value instanceof Error) return "Error(" + value.message + ")";
  if (typeof value === "object") {
    return "{" + Object.entries(value).map(([name, item]) => name + ": " + written(item)).join(", ") + "}";
  }
  return String(value);
}

function fails(run) {
  try {
    run();
    show("nothing was thrown");
  } catch (error) {
    show("thrown");
  }
}
