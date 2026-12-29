// Intel High Definition Audio controller 8086:a2f0: lists the outputs and plays a test tone.
// Sources: "reg.h" = FreeBSD hdac_reg.h, "hdac.c" = FreeBSD hdac.c,
// "HDA" = Intel High Definition Audio Specification 1.0a, "own" = own knowledge.
// start() only prepares the controller. round() never waits for a codec: it sends one command,
// returns, picks up the answer in a later round and works on it in the round after that.
// An earlier run was stopped as "too long" in hex() while the node list was being read. The cause
// is not known. So the work per round is now smaller, and late or slow rounds are logged.

// Controller registers (reg.h)
const GCAP = 0x00;           // reg.h HDAC_GCAP
const VMIN = 0x02;           // reg.h HDAC_VMIN
const VMAJ = 0x03;           // reg.h HDAC_VMAJ
const GCTL = 0x08;           // reg.h HDAC_GCTL
const WAKEEN = 0x0C;         // reg.h HDAC_WAKEEN
const STATESTS = 0x0E;       // reg.h HDAC_STATESTS
const INTCTL = 0x20;         // reg.h HDAC_INTCTL
const CORBLBASE = 0x40;      // reg.h HDAC_CORBLBASE
const CORBUBASE = 0x44;      // reg.h HDAC_CORBUBASE
const CORBWP = 0x48;         // reg.h HDAC_CORBWP
const CORBRP = 0x4A;         // reg.h HDAC_CORBRP
const CORBCTL = 0x4C;        // reg.h HDAC_CORBCTL
const CORBSIZE = 0x4E;       // reg.h HDAC_CORBSIZE
const RIRBLBASE = 0x50;      // reg.h HDAC_RIRBLBASE
const RIRBUBASE = 0x54;      // reg.h HDAC_RIRBUBASE
const RIRBWP = 0x58;         // reg.h HDAC_RIRBWP
const RINTCNT = 0x5A;        // reg.h HDAC_RINTCNT
const RIRBCTL = 0x5C;        // reg.h HDAC_RIRBCTL
const RIRBSTS = 0x5D;        // reg.h HDAC_RIRBSTS
const RIRBSIZE = 0x5E;       // reg.h HDAC_RIRBSIZE
const DPIBLBASE = 0x70;      // reg.h HDAC_DPIBLBASE
const DPIBUBASE = 0x74;      // reg.h HDAC_DPIBUBASE
const SD_FIRST = 0x80;       // reg.h HDAC_SDCTL0
const SD_STEP = 0x20;        // reg.h _HDAC_ISDOFFSET
const SD_CTL = 0x00;         // reg.h _HDAC_OSDCTL
const SD_TAG = 0x02;         // reg.h HDAC_SDCTL2
const SD_STS = 0x03;         // reg.h HDAC_SDSTS
const SD_LPIB = 0x04;        // reg.h _HDAC_OSDPICB
const SD_CBL = 0x08;         // reg.h _HDAC_OSDCBL
const SD_LVI = 0x0C;         // reg.h _HDAC_OSDLVI
const SD_FMT = 0x12;         // reg.h _HDAC_OSDFMT
const SD_BDPL = 0x18;        // reg.h _HDAC_OSDBDPL
const SD_BDPU = 0x1C;        // reg.h _HDAC_OSDBDPU

// Register bits and values
const ALL_ONES_16 = 0xFFFF;  // own: what a missing PCI device reads
const CRST = 0x1;            // reg.h HDAC_GCTL_CRST
const ALL_CODECS = 0x7FFF;   // reg.h HDAC_STATESTS_SDIWAKE_MASK (write 1 clears)
const RING_RUN = 0x02;       // reg.h HDAC_CORBCTL_CORBRUN and HDAC_RIRBCTL_RIRBDMAEN
const RIRB_INT_FLAG = 0x01;  // reg.h HDAC_RIRBCTL_RINTCTL, as hdac.c sets it; INTCTL=0 still blocks interrupts
const SIZE_CAP_256 = 0x40;   // reg.h HDAC_CORBSIZE_CORBSZCAP_256 (same for RIRB)
const SIZE_256 = 0x02;       // reg.h HDAC_CORBSIZE_CORBSIZE_256 (same for RIRB)
const RING_ENTRIES = 256;    // HDA 3.3: entries with size code 2
const CORBRPRST = 0x8000;    // reg.h HDAC_CORBRP_CORBRPRST
const RIRBWPRST = 0x8000;    // reg.h HDAC_RIRBWP_RIRBWPRST
const WP_MASK = 0xFF;        // reg.h HDAC_RIRBWP_RIRBWP_MASK
const RESPONSES_PER_INT = 64; // own: response count before the status flag is set
const RIRB_CLEAR = 0x05;     // reg.h RINTFL | RIRBOIS (write 1 clears)
const SRST = 0x01;           // reg.h HDAC_SDCTL_SRST
const RUN = 0x02;            // reg.h HDAC_SDCTL_RUN
const STREAM_TAG = 1;        // own: any tag from 1 to 15
const TAG_SHIFT = 4;         // reg.h HDAC_SDCTL2_STRM_SHIFT
const STS_CLEAR = 0x1C;      // reg.h DESE | FIFOE | BCIS (write 1 clears)
const FORMAT = 0x0011;       // HDA 3.7.1: 48 kHz, 16 bit, 2 channels
const MAX_STREAMS = 30;      // reg.h HDAC_INTCTL_SIE_MASK
const MAX_CODECS = 15;       // HDA 3.3.9
const MAX_NODES = 128;       // own: short node numbers

// RIRB answer (HDA 3.6.5)
const UNSOLICITED = 0x10;    // HDA 3.6.5: bit 4 of the second word
const FROM_CODEC = 0x0F;     // HDA 3.6.5: bits 3:0 of the second word

// Verbs (HDA 7.3.3)
const GET_PARAM = 0xF00;       // HDA 7.3.3.1
const GET_CONN_ENTRY = 0xF02;  // HDA 7.3.3.3
const GET_PIN_CONTROL = 0xF07; // HDA 7.3.3.13
const GET_PIN_SENSE = 0xF09;   // HDA 7.3.3.15
const GET_EAPD = 0xF0C;        // HDA 7.3.3.16
const GET_GPIO_DATA = 0xF15;   // HDA 7.3.3: read only
const GET_GPIO_ENABLE = 0xF16; // HDA 7.3.3: read only
const GET_GPIO_DIR = 0xF17;    // HDA 7.3.3: read only
const GET_CONFIG = 0xF1C;      // HDA 7.3.3.31: read only, the board's description of a pin
const SET_CONN_SELECT = 0x701; // HDA 7.3.3.2
const SET_POWER = 0x705;       // HDA 7.3.3.10
const SET_STREAM = 0x706;      // HDA 7.3.3.11
const SET_PIN_CONTROL = 0x707; // HDA 7.3.3.13
const SET_EAPD = 0x70C;        // HDA 7.3.3.16
const SET_FORMAT = 0x2;        // HDA 7.3.3.8: 4-bit verb with 16 bits of data
const SET_AMP = 0x3;           // HDA 7.3.3.7: 4-bit verb with 16 bits of data

// Parameters (HDA 7.3.4)
const P_VENDOR = 0x00;       // HDA 7.3.4.1
const P_REVISION = 0x02;     // HDA 7.3.4.2
const P_NODES = 0x04;        // HDA 7.3.4.3
const P_GROUP_TYPE = 0x05;   // HDA 7.3.4.4
const P_WIDGET_CAPS = 0x09;  // HDA 7.3.4.6
const P_PCM = 0x0A;          // HDA 7.3.4.7
const P_PIN_CAPS = 0x0C;     // HDA 7.3.4.9
const P_IN_AMP = 0x0D;       // HDA 7.3.4.10
const P_CONN_LENGTH = 0x0E;  // HDA 7.3.4.11
const P_GPIO_COUNT = 0x11;   // HDA 7.3.4.14
const P_OUT_AMP = 0x12;      // HDA 7.3.4.10

// Fields (HDA 7.3)
const AUDIO_GROUP = 1;       // HDA 7.3.4.4
const TYPE_DAC = 0;          // HDA 7.3.4.6
const TYPE_MIXER = 2;        // HDA 7.3.4.6
const TYPE_SELECTOR = 3;     // HDA 7.3.4.6
const TYPE_PIN = 4;          // HDA 7.3.4.6
const W_IN_AMP = 0x2;        // HDA 7.3.4.6
const W_OUT_AMP = 0x4;       // HDA 7.3.4.6
const W_AMP_OVERRIDE = 0x8;  // HDA 7.3.4.6
const W_CONN_LIST = 0x100;   // HDA 7.3.4.6
const W_DIGITAL = 0x200;     // HDA 7.3.4.6
const W_POWER = 0x400;       // HDA 7.3.4.6
const PIN_PRESENCE = 0x4;    // HDA 7.3.4.9
const PIN_HEADPHONE = 0x8;   // HDA 7.3.4.9
const PIN_OUTPUT = 0x10;     // HDA 7.3.4.9
const PIN_EAPD = 0x10000;    // HDA 7.3.4.9
const CONN_LONG = 0x80;      // HDA 7.3.4.11
const CONN_COUNT = 0x7F;     // HDA 7.3.4.11
const POWER_D0 = 0;          // HDA 7.3.3.10
const OUT_ENABLE = 0x40;     // HDA 7.3.3.13
const HP_ENABLE = 0x80;      // HDA 7.3.3.13
const EAPD_ON = 0x2;         // HDA 7.3.3.16: the other bits are kept
const AMP_OUT = 0x8000;      // HDA 7.3.3.7
const AMP_IN = 0x4000;       // HDA 7.3.3.7
const AMP_BOTH = 0x3000;     // HDA 7.3.3.7: left and right
const AMP_MUTE = 0x80;       // HDA 7.3.3.7
const AMP_INDEX_SHIFT = 8;   // HDA 7.3.3.7
const AMP_INDEX_MAX = 15;    // HDA 7.3.3.7
const NOT_CONNECTED = 1;     // HDA 7.3.3.31: config bits 31:30
const FIXED = 2;             // HDA 7.3.3.31: built in
const DEVICE_LINE = 0;       // HDA 7.3.3.31: config bits 23:20
const DEVICE_SPEAKER = 1;    // HDA 7.3.3.31
const DEVICE_HEADPHONE = 2;  // HDA 7.3.3.31
// HDA 7.3.3.31: names for the config fields
const DEVICES = ["line out", "speaker", "headphone", "CD", "S/PDIF", "digital out", "modem line", "modem handset",
  "line in", "aux", "microphone", "telephony", "S/PDIF in", "digital in", "reserved", "other"];
const COLOURS = ["?", "black", "grey", "blue", "green", "red", "orange", "yellow", "purple", "pink",
  "?", "?", "?", "?", "white", "other"];
const LOCATIONS = ["", "rear", "front", "left", "right", "top", "bottom"];

// Our memory and timing (own)
const MEMORY_BYTES = 32768;
const AT_CORB = 0;
const AT_RIRB = 2048;
const AT_BDL = 4096;           // HDA 3.6.2: 128-byte aligned
const AT_AUDIO = 8192;
const HALF_BYTES = 9600;       // 50 whole periods of 1 kHz
const FRAMES = 4800;           // both halves, 4 bytes per frame
const CHUNK_FRAMES = 120;      // written in one step
const PERIOD = 48;             // frames per 1 kHz wave
const AMPLITUDE = 3000;        // about -21 dB of full scale
const QUIET_QDB = 80;          // 20 dB in quarter dB: the amplifier limit
const MAX_DEPTH = 5;
const TONE_MS = 3000;
const GAP_MS = 1500;
const CYCLE_PAUSE_MS = 10000;
const MAX_CYCLES = 10;
const SENSE_MS = 500;
const ANSWER_MS = 100;         // spread over several rounds, nothing waits
const POWER_MS = 10;           // time for a node to wake up
const SLOW_ROUND_MS = 100;     // rounds slower than this are logged
const LATE_ROUND_MS = 300;     // pauses between rounds longer than this are logged
const SLOW_LOGS = 20;          // at most this many such lines
const PROGRESS_EVERY = 50;     // commands between two progress lines
const HEX_DIGITS = "0123456789abcdef";

let base = 0;
let corbWp = 0;
let rirbRp = 0;
let misses = 0;
let dead = false;
let sd = 0;
let outputs = [];
let jacks = [];
let todo = [];       // stack: the next item is at the end
let fresh = [];      // items added just now, in the order they must run
let pending = null;  // command that waits for its answer
let pauseUntil = 0;
let state = "walk";
let current = 0;
let cycle = 0;
let since = 0;
let waitUntil = 0;
let moved = false;
let senseAt = 0;
let filled = -1;
let commands = 0;
let walkStart = 0;
let slowLogs = 0;
let lastEnd = 0;

// At most 8 steps, whatever the value is.
function hex(v) {
  let n = v >>> 0;
  let text = "";
  for (let i = 0; i < 8; i++) {
    text = HEX_DIGITS[n & 15] + text;
    n = n >>> 4;
    if (n === 0) break;
  }
  return text;
}

// Only for the few short register waits.
function waitFor(isReady, ms) {
  const end = time.now() + ms;
  while (time.now() < end) {
    if (isReady()) return true;
    time.wait(1);
  }
  return isReady();
}

// ---- queue of commands and steps ----
function cmd(codec, node, payload, done) {
  const word = ((codec << 28) | (node << 20) | payload) >>> 0; // HDA 7.3: codec 31:28, node 27:20
  fresh.push({ kind: "cmd", codec: codec, word: word, done: done, deadline: 0 });
}
const step = (run) => { fresh.push({ kind: "step", run: run }); };
const pause = (ms) => { fresh.push({ kind: "pause", ms: ms }); };
const get = (codec, node, verb, data, done) => { cmd(codec, node, (verb << 8) | data, done); };
const set = (codec, node, verb, data) => { cmd(codec, node, (verb << 8) | data, null); };
const setLong = (codec, node, verb, data) => { cmd(codec, node, (verb << 16) | data, null); };
// A parameter without an answer counts as 0.
const param = (codec, node, id, done) => { get(codec, node, GET_PARAM, id, (a) => { done(a === null ? 0 : a); }); };

function flush() {
  for (let i = fresh.length - 1; i >= 0; i--) todo.push(fresh[i]);
  fresh = [];
}

// One item of the list per step, so that no round has much to do.
function eachInTurn(list, run, i) {
  step(() => {
    if (i >= list.length) return;
    run(list[i]);
    eachInTurn(list, run, i + 1);
  });
}

function issue(item) {
  rirbRp = registers.read16(RIRBWP) & WP_MASK; // drop late answers
  corbWp = (corbWp + 1) % RING_ENTRIES;
  memory.write32(base + AT_CORB + corbWp * 4, item.word);
  registers.write16(CORBWP, corbWp);
  commands++;
  if (state === "walk" && commands % PROGRESS_EVERY === 0) {
    log.write(`Still looking: ${commands} commands after ${Math.round(time.now() - walkStart)} ms`);
  }
  item.deadline = time.now() + ANSWER_MS;
  pending = item;
}

// The answer is worked on in a later round.
function finish(answer) {
  const item = pending;
  pending = null;
  if (item.done) {
    step(() => { item.done(answer); });
    flush();
  }
}

function collect() {
  const wp = registers.read16(RIRBWP) & WP_MASK;
  while (rirbRp !== wp) {
    rirbRp = (rirbRp + 1) % RING_ENTRIES;
    const answer = memory.read32(base + AT_RIRB + rirbRp * 8) >>> 0;
    const extra = memory.read32(base + AT_RIRB + rirbRp * 8 + 4);
    registers.write8(RIRBSTS, RIRB_CLEAR);
    if (!(extra & UNSOLICITED) && (extra & FROM_CODEC) === pending.codec) {
      misses = 0;
      finish(answer);
      return;
    }
  }
  if (time.now() < pending.deadline) return;
  log.write(`No answer to ${hex(pending.word)}. CORBRP=${hex(registers.read16(CORBRP))} RIRBWP=${hex(registers.read16(RIRBWP))}`);
  misses++;
  if (misses >= 3) {
    dead = true;
    registers.write8(sd + SD_CTL, 0);
    log.write("The sound chip stopped answering. Giving up.");
    return;
  }
  finish(null);
}

// ---- looking at the codecs ----
function parseConns(replies, count, long) {
  const perReply = long ? 2 : 4;          // HDA 7.3.3.3
  const bits = long ? 16 : 8;
  const rangeBit = long ? 0x8000 : 0x80;  // HDA 7.3.3.3: this entry ends a range
  const list = [];
  let previous = 0;
  for (let i = 0; i < count; i++) {
    const reply = replies[Math.floor(i / perReply)];
    const entry = (reply >>> ((i % perReply) * bits)) & (long ? 0xFFFF : 0xFF);
    const nid = entry & (rangeBit - 1);
    if ((entry & rangeBit) && previous) {
      for (let n = previous + 1; n <= nid && n < MAX_NODES; n++) list.push(n);
    } else {
      list.push(nid);
    }
    previous = nid;
  }
  return list;
}

function readConns(codec, w) {
  param(codec, w.nid, P_CONN_LENGTH, (length) => {
    const long = length & CONN_LONG;
    const count = length & CONN_COUNT;
    const perReply = long ? 2 : 4;
    const replies = [];
    for (let i = 0; i < count; i += perReply) {
      get(codec, w.nid, GET_CONN_ENTRY, i, (a) => { replies.push(a === null ? 0 : a); });
    }
    step(() => { w.conns = parseConns(replies, count, long); });
  });
}

function readNode(g, nid) {
  const c = g.codec;
  get(c, nid, GET_PARAM, P_WIDGET_CAPS, (caps) => {
    if (caps === null) {
      log.write(`Codec ${c} node ${hex(nid)}: no answer, left out.`);
      return;
    }
    const w = { nid: nid, caps: caps, type: (caps >>> 20) & 0xF, pinCaps: 0, config: 0, control: 0, pcm: 0,
      conns: [], inAmp: 0, outAmp: 0 };
    g.widgets.set(nid, w);
    if (w.type === TYPE_PIN) {
      param(c, nid, P_PIN_CAPS, (v) => { w.pinCaps = v; });
      get(c, nid, GET_CONFIG, 0, (v) => { w.config = v === null ? 0 : v; });
      get(c, nid, GET_PIN_CONTROL, 0, (v) => { w.control = v === null ? 0 : v; });
    }
    if (w.type === TYPE_DAC) param(c, nid, P_PCM, (v) => { w.pcm = v; });
    if (w.caps & W_CONN_LIST) readConns(c, w);
    if (w.caps & W_IN_AMP) {
      if (w.caps & W_AMP_OVERRIDE) param(c, nid, P_IN_AMP, (v) => { w.inAmp = v; });
      else w.inAmp = g.inAmp;
    }
    if (w.caps & W_OUT_AMP) {
      if (w.caps & W_AMP_OVERRIDE) param(c, nid, P_OUT_AMP, (v) => { w.outAmp = v; });
      else w.outAmp = g.outAmp;
    }
    step(() => {
      let more = "";
      if (w.type === TYPE_PIN) more = ` pinCaps=${hex(w.pinCaps)} config=${hex(w.config)} control=${hex(w.control)}`;
      if (w.type === TYPE_DAC) more = ` pcm=${hex(w.pcm)}`;
      log.write(`Codec ${c} node ${hex(nid)}: type ${w.type} caps=${hex(w.caps)} from=[${w.conns.map((n) => hex(n)).join(",")}] inAmp=${hex(w.inAmp)} outAmp=${hex(w.outAmp)}${more}`);
    });
  });
}

// From a pin back to an analog output converter.
function findPath(widgets, nid, depth, tried) {
  const w = widgets.get(nid);
  if (!w) return null;
  if (w.type === TYPE_DAC) return (w.caps & W_DIGITAL) ? null : [{ w: w, index: -1 }];
  if (depth > 0 && w.type !== TYPE_MIXER && w.type !== TYPE_SELECTOR) return null;
  if (depth >= MAX_DEPTH) return null;
  const key = `${nid}/${depth}`;
  if (tried.has(key)) return null;
  tried.add(key);
  for (let i = 0; i < w.conns.length && i <= AMP_INDEX_MAX; i++) {
    const rest = findPath(widgets, w.conns[i], depth + 1, tried);
    if (rest) return [{ w: w, index: i }].concat(rest);
  }
  return null;
}

// After all nodes are known: silence converters, list and remember outputs.
function useNode(g, nid) {
  const w = g.widgets.get(nid);
  if (!w) return;
  const codec = g.codec;
  // Silence what an earlier program may have left on.
  if (w.type === TYPE_DAC) set(codec, nid, SET_STREAM, 0);
  if (w.type !== TYPE_PIN) return;
  const connectivity = (w.config >>> 30) & 3;
  const device = (w.config >>> 20) & 0xF;
  if (!(w.pinCaps & PIN_OUTPUT) || connectivity === NOT_CONNECTED) return;
  set(codec, nid, SET_PIN_CONTROL, 0);
  const location = LOCATIONS[(w.config >>> 24) & 0xF] || "";
  const where = connectivity === FIXED ? "built in" : `${location} socket, colour ${COLOURS[(w.config >>> 12) & 0xF]}`;
  const name = `${DEVICES[device]} (${where}, chip ${codec}, node ${hex(nid)})`;
  log.write(`Connection found: ${name}`);
  if (connectivity !== FIXED && (w.pinCaps & PIN_PRESENCE)) jacks.push({ codec: codec, nid: nid, name: name, present: -1 });
  if (device !== DEVICE_LINE && device !== DEVICE_SPEAKER && device !== DEVICE_HEADPHONE) {
    log.write("  No test tone here (digital or other kind).");
    return;
  }
  const path = (w.caps & W_DIGITAL) ? null : findPath(g.widgets, nid, 0, new Set());
  if (!path) {
    log.write("  No analog way to it found, no test tone.");
    return;
  }
  log.write(`  Way: ${path.map((s) => hex(s.w.nid)).join(" <- ")}`);
  outputs.push({ codec: codec, fg: g.fg, path: path, pin: w, device: device, name: name, eapdBefore: -1 });
}

function readGroup(g) {
  const c = g.codec;
  const fg = g.fg;
  param(c, fg, P_IN_AMP, (v) => { g.inAmp = v; });
  param(c, fg, P_OUT_AMP, (v) => { g.outAmp = v; });
  param(c, fg, P_GPIO_COUNT, (v) => { log.write(`Codec ${c} audio group ${hex(fg)}: GPIOs=${hex(v)}`); });
  get(c, fg, GET_GPIO_DATA, 0, (v) => { log.write(`Codec ${c} GPIO data=${hex(v)}`); });
  get(c, fg, GET_GPIO_ENABLE, 0, (v) => { log.write(`Codec ${c} GPIO enable=${hex(v)}`); });
  get(c, fg, GET_GPIO_DIR, 0, (v) => { log.write(`Codec ${c} GPIO direction=${hex(v)}`); });
  param(c, fg, P_NODES, (nodes) => {
    log.write(`Codec ${c}: nodes=${hex(nodes)}`);
    const first = (nodes >>> 16) & 0xFF;  // HDA 7.3.4.3
    const count = nodes & 0xFF;           // HDA 7.3.4.3
    const list = [];
    for (let nid = first; nid < first + count && nid < MAX_NODES; nid++) list.push(nid);
    step(() => { log.write(`Codec ${c}: inAmp=${hex(g.inAmp)} outAmp=${hex(g.outAmp)}, reading ${list.length} nodes`); });
    eachInTurn(list, (nid) => { readNode(g, nid); }, 0);
    eachInTurn(list, (nid) => { useNode(g, nid); }, 0);
  });
}

function readGroupType(codec, fg) {
  param(codec, fg, P_GROUP_TYPE, (v) => {
    const type = v & 0xFF;
    log.write(`Codec ${codec} group ${hex(fg)}: type ${type}`);
    if (type !== AUDIO_GROUP) return;
    set(codec, fg, SET_POWER, POWER_D0);
    pause(POWER_MS);
    step(() => { readGroup({ codec: codec, fg: fg, inAmp: 0, outAmp: 0, widgets: new Map() }); });
  });
}

function readCodec(codec) {
  get(codec, 0, GET_PARAM, P_VENDOR, (vendor) => {
    if (vendor === null) return;
    param(codec, 0, P_REVISION, (revision) => {
      log.write(`Codec ${codec}: vendor and chip ${hex(vendor)}, revision ${hex(revision)}`);
    });
    param(codec, 0, P_NODES, (nodes) => {
      const first = (nodes >>> 16) & 0xFF;
      const count = nodes & 0xFF;
      for (let fg = first; fg < first + count && fg < MAX_NODES; fg++) readGroupType(codec, fg);
    });
  });
}

// ---- controller ----
function resetController() {
  const gcap = registers.read16(GCAP);
  log.write(`GCAP=${hex(gcap)} version ${registers.read8(VMAJ)}.${registers.read8(VMIN)} GCTL=${hex(registers.read32(GCTL))}`);
  if (gcap === ALL_ONES_16) return false;
  registers.write32(INTCTL, 0);
  // reg.h HDAC_GCAP_ISS, _OSS, _BSS
  const streams = ((gcap >> 8) & 15) + ((gcap >> 12) & 15) + ((gcap >> 3) & 31);
  for (let n = 0; n < streams && n < MAX_STREAMS; n++) {
    const at = SD_FIRST + n * SD_STEP;
    registers.write8(at + SD_CTL, 0);
    if (!waitFor(() => !(registers.read8(at + SD_CTL) & RUN), 20)) log.write(`Stream ${n} does not stop.`);
  }
  registers.write8(CORBCTL, 0);
  registers.write8(RIRBCTL, 0);
  if (!waitFor(() => !(registers.read8(CORBCTL) & RING_RUN) && !(registers.read8(RIRBCTL) & RING_RUN), 50)) log.write("Rings do not stop.");
  registers.write32(DPIBLBASE, 0);
  registers.write32(DPIBUBASE, 0);
  registers.write16(STATESTS, ALL_CODECS);
  registers.write32(GCTL, 0);
  if (!waitFor(() => !(registers.read32(GCTL) & CRST), 100)) {
    log.write("Controller does not enter reset.");
    return false;
  }
  time.wait(1);
  registers.write32(GCTL, CRST);
  if (!waitFor(() => registers.read32(GCTL) & CRST, 100)) {
    log.write("Controller stays in reset.");
    return false;
  }
  time.wait(2); // hdac.c hdac_reset: at least 521 us for the codecs
  return true;
}

function start() {
  const begin = time.now();
  if (!resetController()) return false;
  const gcap = registers.read16(GCAP);
  const major = registers.read8(VMAJ);
  const minor = registers.read8(VMIN);
  const inputs = (gcap >> 8) & 15;
  const outStreams = (gcap >> 12) & 15;
  log.write(`After reset: GCAP=${hex(gcap)} version ${major}.${minor}, ${inputs} inputs, ${outStreams} outputs`);
  if (major !== 1 || minor !== 0 || outStreams === 0) return false; // HDA 3.3: version 1.0
  registers.write16(WAKEEN, 0);
  registers.write32(INTCTL, 0);

  const corbSizes = registers.read8(CORBSIZE);
  const rirbSizes = registers.read8(RIRBSIZE);
  log.write(`CORBSIZE=${hex(corbSizes)} RIRBSIZE=${hex(rirbSizes)}`);
  if (!(corbSizes & SIZE_CAP_256) || !(rirbSizes & SIZE_CAP_256)) {
    log.write("Rings of 256 entries are not offered. This driver needs them.");
    return false;
  }
  base = memory.take(MEMORY_BYTES);
  if (!base) return false;
  sd = SD_FIRST + inputs * SD_STEP; // reg.h _HDAC_OSDOFFSET: first output stream
  registers.write8(CORBSIZE, SIZE_256);
  registers.write8(RIRBSIZE, SIZE_256);

  registers.write32(CORBLBASE, base + AT_CORB);
  registers.write32(CORBUBASE, 0);
  registers.write16(CORBWP, 0);
  registers.write16(CORBRP, CORBRPRST);
  if (!waitFor(() => registers.read16(CORBRP) & CORBRPRST, 10)) log.write("CORB reset bit does not read back (allowed).");
  registers.write16(CORBRP, 0);
  if (!waitFor(() => !(registers.read16(CORBRP) & CORBRPRST), 10)) log.write("CORB reset bit stays set.");
  registers.write32(RIRBLBASE, base + AT_RIRB);
  registers.write32(RIRBUBASE, 0);
  registers.write16(RIRBWP, RIRBWPRST);
  registers.write16(RINTCNT, RESPONSES_PER_INT);
  registers.write8(RIRBSTS, RIRB_CLEAR);
  registers.write8(CORBCTL, RING_RUN);
  registers.write8(RIRBCTL, RING_RUN | RIRB_INT_FLAG);
  time.wait(1);
  log.write(`CORBCTL=${hex(registers.read8(CORBCTL))} RIRBCTL=${hex(registers.read8(RIRBCTL))}`);

  waitFor(() => registers.read16(STATESTS) !== 0, 100);
  time.wait(10);
  const present = registers.read16(STATESTS);
  log.write(`Codecs present (STATESTS)=${hex(present)}`);
  for (let codec = 0; codec < MAX_CODECS; codec++) {
    if (present & (1 << codec)) readCodec(codec);
  }
  flush();
  if (!present) log.write("No codec answers. Nothing can be played.");
  walkStart = time.now();
  log.write(`Controller ready after ${Math.round(walkStart - begin)} ms. Now looking at the codecs.`);
  return true;
}

// ---- tone ----
function amps(out) {
  const list = [];
  out.path.forEach((s) => {
    const type = s.w.type;
    if ((type === TYPE_MIXER || type === TYPE_SELECTOR) && (s.w.caps & W_IN_AMP)) {
      list.push({ nid: s.w.nid, output: false, index: s.index, caps: s.w.inAmp, w: s.w });
    }
    if (s.w.caps & W_OUT_AMP) list.push({ nid: s.w.nid, output: true, index: 0, caps: s.w.outAmp, w: s.w });
  });
  return list;
}

// HDA 7.3.4.10: 0 dB step in bits 6:0, step size in bits 22:16 (quarter dB, plus 1), mute bit 31.
const zeroStep = (caps) => caps & 0x7F;
const stepSize = (caps) => ((caps >>> 16) & 0x7F) + 1;
const canMute = (caps) => (caps >>> 31) === 1;

function setAmp(codec, a, index, value) {
  const side = a.output ? AMP_OUT : AMP_IN;
  setLong(codec, a.nid, SET_AMP, side | AMP_BOTH | (index << AMP_INDEX_SHIFT) | value);
}

// Sets the whole way; returns how many quarter dB of the 20 dB are still missing.
function openPath(out) {
  const c = out.codec;
  const list = amps(out);
  let chosen = null;
  let range = 0;
  for (let i = list.length - 1; i >= 0; i--) { // from the converter side
    const r = zeroStep(list[i].caps) * stepSize(list[i].caps);
    if (r > range && range < QUIET_QDB) {
      chosen = list[i];
      range = r;
    }
  }
  let reached = 0;
  list.forEach((a) => {
    let gain = zeroStep(a.caps);
    if (a === chosen) {
      gain = Math.max(0, gain - Math.ceil(QUIET_QDB / stepSize(a.caps)));
      reached = (zeroStep(a.caps) - gain) * stepSize(a.caps);
      log.write(`  Volume: node ${hex(a.nid)} step ${gain}, ${reached / 4} dB down`);
    }
    if (!a.output && a.w.type === TYPE_MIXER) {
      for (let i = 0; i < a.w.conns.length && i <= AMP_INDEX_MAX; i++) {
        if (i !== a.index) setAmp(c, a, i, canMute(a.caps) ? AMP_MUTE : 0);
      }
    }
    setAmp(c, a, a.index, gain);
  });
  return Math.max(0, QUIET_QDB - reached);
}

// Only while the stream is stopped. One part of the tone per step.
function fillChunk(wave, from) {
  for (let i = from; i < from + CHUNK_FRAMES && i < FRAMES; i++) {
    memory.write32(base + AT_AUDIO + i * 4, wave[i % PERIOD]);
  }
}

function fillList() {
  for (let i = 0; i < 2; i++) { // HDA 3.6.3: address, upper address, length, flags
    const entry = base + AT_BDL + i * 16;
    memory.write32(entry, base + AT_AUDIO + i * HALF_BYTES);
    memory.write32(entry + 4, 0);
    memory.write32(entry + 8, HALF_BYTES);
    memory.write32(entry + 12, 0);
  }
}

function queueFill(amplitude) {
  if (amplitude === filled) return;
  const wave = [];
  for (let i = 0; i < PERIOD; i++) {
    const sample = Math.round(amplitude * Math.sin(2 * Math.PI * i / PERIOD)) & 0xFFFF;
    wave.push((sample | (sample << 16)) >>> 0); // left and right
  }
  for (let from = 0; from < FRAMES; from += CHUNK_FRAMES) {
    const first = from;
    step(() => { fillChunk(wave, first); });
  }
  step(() => {
    fillList();
    filled = amplitude;
  });
}

function prepareStream() {
  registers.write8(sd + SD_CTL, 0);
  waitFor(() => !(registers.read8(sd + SD_CTL) & RUN), 20);
  registers.write8(sd + SD_CTL, SRST);
  if (!waitFor(() => registers.read8(sd + SD_CTL) & SRST, 20)) return false;
  registers.write8(sd + SD_CTL, 0);
  if (!waitFor(() => !(registers.read8(sd + SD_CTL) & SRST), 20)) return false;
  registers.write32(sd + SD_CBL, HALF_BYTES * 2);
  registers.write16(sd + SD_LVI, 1);
  registers.write16(sd + SD_FMT, FORMAT);
  registers.write32(sd + SD_BDPL, base + AT_BDL);
  registers.write32(sd + SD_BDPU, 0);
  registers.write8(sd + SD_TAG, STREAM_TAG << TAG_SHIFT);
  registers.write8(sd + SD_STS, STS_CLEAR);
  return true;
}

// Queues the steps that end a tone. "after" runs when they are done.
function queueStop(out, after) {
  const c = out.codec;
  step(() => {
    registers.write8(sd + SD_CTL, 0);
    waitFor(() => !(registers.read8(sd + SD_CTL) & RUN), 20);
    amps(out).forEach((a) => { setAmp(c, a, a.index, canMute(a.caps) ? AMP_MUTE : 0); });
    set(c, out.pin.nid, SET_PIN_CONTROL, 0);
    // Put EAPD back only if it was read from this pin.
    if (out.eapdBefore >= 0) set(c, out.pin.nid, SET_EAPD, out.eapdBefore);
    out.eapdBefore = -1;
    set(c, out.path[out.path.length - 1].w.nid, SET_STREAM, 0);
    step(after);
  });
}

function runTone(out) {
  const jack = jacks.find((j) => j.codec === out.codec && j.nid === out.pin.nid);
  log.write(`TEST TONE NOW: ${out.name}${jack && jack.present === 0 ? " - nothing seems to be plugged in there" : ""}`);
  registers.write8(sd + SD_CTL, RUN);
  state = "playing";
  since = time.now();
  moved = false;
}

function openStream(out) {
  const c = out.codec;
  if (!prepareStream()) {
    log.write("The output stream does not reset. Tests stopped.");
    queueStop(out, () => { state = "done"; });
    return;
  }
  const hp = (out.device === DEVICE_HEADPHONE && (out.pin.pinCaps & PIN_HEADPHONE)) ? HP_ENABLE : 0;
  set(c, out.pin.nid, SET_PIN_CONTROL, OUT_ENABLE | hp);
  if (out.pin.pinCaps & PIN_EAPD) {
    get(c, out.pin.nid, GET_EAPD, 0, (eapd) => {
      if (eapd !== null) {
        out.eapdBefore = eapd & 0xFF;
        set(c, out.pin.nid, SET_EAPD, out.eapdBefore | EAPD_ON);
      }
    });
  }
  const dac = out.path[out.path.length - 1].w;
  setLong(c, dac.nid, SET_FORMAT, FORMAT);
  set(c, dac.nid, SET_STREAM, STREAM_TAG << TAG_SHIFT);
  step(() => { runTone(out); });
}

function queueTone(out) {
  const c = out.codec;
  set(c, out.fg, SET_POWER, POWER_D0);
  out.path.forEach((s) => {
    if (s.w.caps & W_POWER) set(c, s.w.nid, SET_POWER, POWER_D0);
  });
  pause(POWER_MS);
  step(() => {
    out.path.forEach((s) => {
      if (s.w.type !== TYPE_MIXER && s.index >= 0 && s.w.conns.length > 1) set(c, s.w.nid, SET_CONN_SELECT, s.index);
    });
    const missing = openPath(out);
    // 80 quarter dB are a factor of 10: what the amplifiers cannot do, the samples do.
    queueFill(Math.round(AMPLITUDE * Math.pow(10, -missing / 80)));
    step(() => { openStream(out); });
  });
}

// ---- rounds ----
function senseJack(j) {
  get(j.codec, j.nid, GET_PIN_SENSE, 0, (answer) => {
    if (answer === null) return;
    const present = answer >>> 31; // HDA 7.3.3.15: bit 31 = something is plugged in
    if (present === j.present) return;
    log.write(`${j.name}: ${present ? "something is plugged in" : "nothing plugged in"}`);
    // Plugging something in after the tests are over starts them again.
    if (present && j.present === 0 && state === "done" && outputs.length) {
      state = "next";
      current = 0;
      cycle = 0;
      waitUntil = time.now() + GAP_MS;
    }
    j.present = present;
  });
}

function walkDone() {
  log.write(`Looked at the codecs in ${Math.round(time.now() - walkStart)} ms with ${commands} commands.`);
  if (outputs.length) {
    log.write(`${outputs.length} connections will get a test tone, one after another.`);
    state = "next";
    waitUntil = time.now() + GAP_MS;
  } else {
    log.write("No speaker or headphone connection that I can test.");
    state = "done";
  }
}

function watchTone() {
  if (registers.read32(sd + SD_LPIB) !== 0) moved = true;
  if (time.now() - since < TONE_MS) return;
  const out = outputs[current];
  const status = registers.read8(sd + SD_STS);
  registers.write8(sd + SD_CTL, 0);
  if (moved) log.write(`TONE SENT: ${out.name}. Did you hear it?`);
  else log.write(`The tone did NOT run: position stayed 0, stream status ${hex(status)}.`);
  state = "stopping";
  queueStop(out, () => {
    current++;
    state = "next";
    waitUntil = time.now() + GAP_MS;
  });
  flush();
}

// At most one answer is picked up, or one item is started, per round.
function work() {
  if (state === "playing") watchTone();
  if (pending) {
    collect();
    return;
  }
  const now = time.now();
  if (todo.length) {
    if (now < pauseUntil) return;
    const item = todo.pop();
    if (item.kind === "cmd") issue(item);
    else if (item.kind === "pause") pauseUntil = now + item.ms;
    else item.run();
    flush();
    return;
  }
  if (state === "walk") {
    walkDone();
    return;
  }
  if (jacks.length && now >= senseAt) {
    senseAt = now + SENSE_MS;
    jacks.forEach((j) => { senseJack(j); });
    flush();
    return;
  }
  if (state !== "next" || now < waitUntil) return;
  if (current >= outputs.length) {
    current = 0;
    cycle++;
    if (cycle >= MAX_CYCLES) {
      state = "done";
      log.write("Tests finished.");
    } else {
      waitUntil = now + CYCLE_PAUSE_MS;
      log.write("All connections tried. Starting again in 10 seconds.");
    }
    return;
  }
  state = "preparing";
  queueTone(outputs[current]);
  flush();
}

function round() {
  if (dead) return;
  const begin = time.now();
  if (lastEnd && begin - lastEnd > LATE_ROUND_MS && slowLogs < SLOW_LOGS) {
    slowLogs++;
    log.write(`A late round: ${Math.round(begin - lastEnd)} ms after the one before`);
  }
  work();
  lastEnd = time.now();
  const took = lastEnd - begin;
  if (took > SLOW_ROUND_MS && slowLogs < SLOW_LOGS) {
    slowLogs++;
    log.write(`A slow round: ${Math.round(took)} ms, state ${state}, ${commands} commands so far`);
  }
}
