// Blitz answers `fetch` at once, from what is there. This one waits for the file.
(() => {
    const answer = globalThis.fetch;
    const send = globalThis.__blitz_send_message;
    const waiting = new Map();
    let last = 0;
    globalThis.fetch = function fetch(input, init) {
        return new Promise((resolve, reject) => {
            const address = input && typeof input === "object" && "url" in input ? input.url : input;
            const file = new URL(String(address), location.href).href.split("#")[0];
            const method = String(init?.method ?? input?.method ?? "GET").toUpperCase();
            if (method !== "GET") {
                reject(new TypeError("Only GET is possible here"));
                return;
            }
            last += 1;
            waiting.set(last, () => answer(file).then(resolve, reject));
            send(last + " " + file);
        });
    };
    Object.defineProperty(globalThis, "__evolos_answer", {
        value: (id) => {
            const next = waiting.get(id);
            waiting.delete(id);
            next?.();
        },
    });
})();
