// Everything that calls a function of the program. Written in the language
// itself, so that each call pays for its steps and no Rust function waits.

function arrayFrom(source, change) {
  let list = [];
  if (source === undefined || source === null) {
    throw new Error("Array.from needs a list or a length.");
  }
  if (typeof source === "string" || Array.isArray(source) || source.size !== undefined) {
    list = [...source];
  } else {
    const count = Math.trunc(source.length) || 0;
    if (change === undefined) {
      for (let i = 0; i < count; i++) list.push(source[i]);
      return list;
    }
    for (let i = 0; i < count; i++) list.push(change(source[i], i));
    return list;
  }
  if (change === undefined) return list;
  return map(list, change);
}

function forEach(list, run) {
  const count = list.length;
  for (let i = 0; i < count && i < list.length; i++) run(list[i], i, list);
}

function map(list, change) {
  const count = list.length;
  const result = [];
  for (let i = 0; i < count; i++) result.push(change(list[i], i, list));
  return result;
}

function filter(list, isWanted) {
  const count = list.length;
  const result = [];
  for (let i = 0; i < count && i < list.length; i++) {
    const item = list[i];
    if (isWanted(item, i, list)) result.push(item);
  }
  return result;
}

function find(list, isWanted) {
  const count = list.length;
  for (let i = 0; i < count; i++) {
    const item = list[i];
    if (isWanted(item, i, list)) return item;
  }
}

function findIndex(list, isWanted) {
  const count = list.length;
  for (let i = 0; i < count; i++) if (isWanted(list[i], i, list)) return i;
  return -1;
}

function findLast(list, isWanted) {
  for (let i = list.length - 1; i >= 0; i--) {
    const item = list[i];
    if (isWanted(item, i, list)) return item;
  }
}

function findLastIndex(list, isWanted) {
  for (let i = list.length - 1; i >= 0; i--) if (isWanted(list[i], i, list)) return i;
  return -1;
}

function some(list, isWanted) {
  const count = list.length;
  for (let i = 0; i < count && i < list.length; i++) {
    if (isWanted(list[i], i, list)) return true;
  }
  return false;
}

function every(list, isWanted) {
  const count = list.length;
  for (let i = 0; i < count && i < list.length; i++) {
    if (!isWanted(list[i], i, list)) return false;
  }
  return true;
}

function reduce(list, add, ...start) {
  const count = list.length;
  let i = 0;
  let result = start[0];
  if (start.length === 0) {
    if (count === 0) throw new Error("reduce needs a start value for an empty list.");
    result = list[0];
    i = 1;
  }
  for (; i < count && i < list.length; i++) result = add(result, list[i], i, list);
  return result;
}

function reduceRight(list, add, ...start) {
  let i = list.length - 1;
  let result = start[0];
  if (start.length === 0) {
    if (i < 0) throw new Error("reduceRight needs a start value for an empty list.");
    result = list[i];
    i--;
  }
  for (; i >= 0; i--) result = add(result, list[i], i, list);
  return result;
}

function flatMap(list, change) {
  const count = list.length;
  const result = [];
  for (let i = 0; i < count && i < list.length; i++) {
    const items = change(list[i], i, list);
    if (Array.isArray(items)) result.push(...items);
    else result.push(items);
  }
  return result;
}

function sort(list, compare) {
  let from = [];
  let missing = 0;
  for (const item of list) {
    if (item === undefined) missing++;
    else from.push(item);
  }
  const count = from.length;
  let to = Array(count);
  for (let size = 1; size < count; size *= 2) {
    for (let start = 0; start < count; start += 2 * size) {
      const middle = Math.min(start + size, count);
      const end = Math.min(start + 2 * size, count);
      let a = start;
      let b = middle;
      for (let i = start; i < end; i++) {
        if (b >= end || (a < middle && !(compare(from[b], from[a]) < 0))) to[i] = from[a++];
        else to[i] = from[b++];
      }
    }
    const next = from;
    from = to;
    to = next;
  }
  for (let i = 0; i < missing; i++) from[count + i] = undefined;
  from.length = count + missing;
  list.splice(0, list.length, ...from);
  return list;
}

function toSorted(list, compare) {
  const copy = [...list];
  if (compare === undefined) return copy.sort();
  return sort(copy, compare);
}

function replace(text, wanted, change) {
  text = String(text);
  wanted = String(wanted);
  const place = text.indexOf(wanted);
  if (place < 0) return text;
  const rest = text.slice(place + wanted.length);
  const start = text.slice(0, place);
  if (typeof change === "function") return start + change(wanted, place, text) + rest;
  return start + filled(change, wanted) + rest;
}

function replaceAll(text, wanted, change) {
  text = String(text);
  wanted = String(wanted);
  const parts = text.split(wanted);
  if (typeof change !== "function") {
    const between = filled(change, wanted);
    if (wanted === "") return between + parts.join(between) + (text === "" ? "" : between);
    return parts.join(between);
  }
  const result = [parts[0]];
  let place = parts[0].length;
  for (let i = 1; i < parts.length; i++) {
    result.push(change(wanted, place, text), parts[i]);
    place += wanted.length + parts[i].length;
  }
  return result.join("");
}

function filled(change, wanted) {
  change = String(change);
  if (!change.includes("$")) return change;
  return change.split("$$").map(part => part.split("$&").join(wanted)).join("$");
}

function forEachIn(all, run) {
  const isMap = all instanceof Map;
  for (const item of all) {
    if (isMap) run(item[1], item[0], all);
    else run(item, item, all);
  }
}

function groupBy(list, name) {
  const result = {};
  let i = 0;
  for (const item of list) {
    const group = name(item, i++);
    if (Object.hasOwn(result, group)) result[group].push(item);
    else result[group] = [item];
  }
  return result;
}

function groupInMap(list, name) {
  const result = new Map();
  let i = 0;
  for (const item of list) {
    const group = name(item, i++);
    if (result.has(group)) result.get(group).push(item);
    else result.set(group, [item]);
  }
  return result;
}
