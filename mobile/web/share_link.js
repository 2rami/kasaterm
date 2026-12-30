// 링크로 보기의 브라우저 쪽 줄 — 카사넷 연결 하나를 열쇠로 잠그고, 그 안에 물음과 화면 소켓 여럿을 번호로 나눠 싣는다.
// 컴퓨터 쪽 짝은 crates/kasa-remote/src/share/live.rs, 부르는 쪽은 lib/share_link_web.dart 다.
import { agree, fromBase64, makeKey, pointOf, toBase64 } from './share_lock.js';

const STATE = 0, ASK = 1, SOCKET = 2, TEXT = 3, BYTES = 4, CLOSE = 5, HEAD = 6, DATA = 7, END = 8;
const RELAY = '.relay.n0.iroh.link/';
const encode = (value) => new TextEncoder().encode(typeof value === 'string' ? value : JSON.stringify(value));
const decode = (bytes) => new TextDecoder().decode(bytes);

/** `#중계.문.열쇠`. 중계는 앞 이름만 적는다 — 누가 링크를 지어내도 공용 중계 말고 다른 서버로는 붙지 않는다. */
export function readLink(hash) {
  const [relay, id, key, ...rest] = hash.replace(/^#/, '').split('.');
  if (rest.length || !/^[a-z0-9]+(-[a-z0-9]+)*$/.test(relay) || ![id, key].every((part) => /^[\w-]{43}$/.test(part ?? ''))) return null;
  return { relay: `https://${relay}${RELAY}`, id, key: fromBase64(key) };
}

/** 카사넷으로 건다. 받는 것은 `{send, recv, close}` — `mobile/share_wasm` 이 구운 것이다. */
async function dial({ relay, id }) {
  const net = await import('./share_net/kasa_share_wasm.js');
  await net.default();
  return net.Line.dial([...fromBase64(id)].map((byte) => byte.toString(16).padStart(2, '0')).join(''), relay);
}

/** 이 브라우저의 열쇠. 꺼낼 수 없는 모양으로 두고 링크마다 따로 만든다. 저장이 막힌 창(개인 정보 보호)이면 이 탭 동안만 쓴다. */
export async function deviceKey(id) {
  const store = await new Promise((done) => {
    try {
      const open = indexedDB.open('kasa-share', 1);
      open.onupgradeneeded = () => open.result.createObjectStore('keys');
      open.onsuccess = () => done(open.result);
      open.onerror = () => done(null);
    } catch { done(null); }
  });
  const run = (mode, work) => new Promise((done) => {
    if (!store) return done(null);
    const ask = work(store.transaction('keys', mode).objectStore('keys'));
    ask.onsuccess = () => done(ask.result);
    ask.onerror = () => done(null);
  });
  const held = await run('readonly', (keys) => keys.get(id));
  if (held) return held;
  const made = await makeKey();
  // 지난 링크의 열쇠는 쓸 데가 없다.
  await run('readwrite', (keys) => keys.clear());
  await run('readwrite', (keys) => keys.put(made, id));
  return made;
}

export function phoneName(agent = globalThis.navigator?.userAgent ?? '') {
  const device = /iPhone/.test(agent) ? '아이폰' : /iPad/.test(agent) ? '아이패드' : /Android/.test(agent) ? '안드로이드' : /Mac/.test(agent) ? '맥' : /Windows/.test(agent) ? '윈도우' : '브라우저';
  const app = /CriOS|Chrome/.test(agent) ? '크롬' : /SamsungBrowser/.test(agent) ? '삼성 인터넷' : /Safari/.test(agent) ? '사파리' : '';
  return [device, app].filter(Boolean).join(' · ');
}

/** 컴퓨터는 20초마다 말을 건다. 이보다 오래 조용하면 끊긴 것이다. */
const QUIET = 50_000;
const quiet = (link) => new Promise((_, fail) => { clearTimeout(link.watch); link.watch = setTimeout(() => fail(new Error('quiet')), QUIET); });

/** 늦게 온 줄은 버린다. */
const soon = (line, ms) => new Promise((go, fail) => {
  const late = setTimeout(() => { fail(new Error('late')); line.then((made) => made.close(), () => {}); }, ms);
  line.then((made) => { clearTimeout(late); go(made); }, (error) => { clearTimeout(late); fail(error); });
});

/** 끊기면 다시 붙는다. 닫힌 링크·거절은 다시 붙지 않는다. `tell` 은 상태가 바뀔 때마다 불린다. */
export class ShareLink {
  constructor(link, tell, { device, reach = dial, phone = phoneName() } = {}) {
    Object.assign(this, { link, tell, device, reach, phone });
    this.next = 1;
    this.asks = new Map();
    this.sockets = new Map();
    this.waiting = [];
    this.wait = 500;
    this.connect();
  }

  async connect() {
    const turn = (this.turn = (this.turn ?? 0) + 1);
    try {
      this.device ??= await deviceKey(this.link.id);
      const session = await makeKey();
      const line = await soon(this.reach(this.link), 12_000);
      if (turn !== this.turn || this.over) return line.close();
      this.line = line;
      this.heardAt = Date.now();
      await line.send(encode({ v: 1, session: toBase64(await pointOf(session)), device: toBase64(await pointOf(this.device)) }));
      const hello = JSON.parse(decode(await line.recv()));
      const lock = await agree({ id: this.link.id, linkKey: this.link.key, session, device: this.device, theirs: hello.keys.map(fromBase64) });
      // 잠그는 차례가 곧 번호라, 앞의 것이 나간 뒤에 다음을 잠근다.
      let queue = Promise.resolve();
      this.send = (bytes) => { queue = queue.then(async () => line.send(await lock.seal(bytes))).catch(() => line.close()); };
      this.send(encode({ phone: this.phone }));
      for (;;) {
        const sealed = await Promise.race([line.recv(), quiet(this)]);
        if (turn !== this.turn) return;
        this.hear(await lock.open(sealed), lock.number);
      }
    } catch {
      if (turn !== this.turn || this.over) return;
      this.line?.close();
      this.line = null;
      this.lost();
    }
  }

  hear(plain, number) {
    this.heardAt = Date.now();
    const view = new DataView(plain.buffer, plain.byteOffset, plain.length);
    const [kind, at, body] = [plain[0], view.getUint32(1), plain.subarray(5)];
    if (kind === STATE) {
      const state = JSON.parse(decode(body));
      if (state.state === 'over') return this.finish(state.why);
      this.wait = 500;
      // 화면에 띄우는 숫자는 받은 것이 아니라 이 줄의 열쇠에서 뽑은 것이다 — 사이에 낀 쪽이 숫자를 맞춰 줄 수 없게.
      this.open = state.state === 'open';
      this.opened ||= this.open;
      this.lostAt = null;
      this.tell(JSON.stringify({ ...state, number }));
      if (this.open) for (const go of this.waiting.splice(0)) go();
      return;
    }
    const ask = this.asks.get(at);
    if (ask) {
      if (kind === HEAD) Object.assign(ask, JSON.parse(decode(body)));
      if (kind === DATA) ask.parts.push(body.slice());
      if (kind === END) { this.asks.delete(at); ask.done(ask); }
      return;
    }
    const socket = this.sockets.get(at);
    if (!socket) return;
    if (kind === TEXT) socket.hear(decode(body));
    if (kind === BYTES) socket.hear(body.slice());
    if (kind === CLOSE) { this.sockets.delete(at); socket.closed(); }
  }

  lost(now = Date.now()) {
    this.open = false;
    this.drop();
    this.lostAt ??= now;
    // 닫힌 링크는 문 자체가 없어 답도 없다. 잠깐 끊긴 것과 가리려고 얼마쯤 걸어 본 뒤에 그렇게 말하고, 그 뒤로도 걸어 본다.
    const gone = now - this.lostAt > (this.opened ? 60_000 : 15_000);
    this.tell(JSON.stringify(gone ? { state: 'over', why: 'gone' } : { state: 'lost' }));
    this.retry = setTimeout(() => this.connect(), this.wait);
    this.wait = Math.min(this.wait * 2, 8000);
  }

  finish(why) {
    this.over = why;
    this.open = false;
    clearTimeout(this.retry);
    this.drop();
    this.tell(JSON.stringify({ state: 'over', why }));
    this.line?.close();
  }

  drop() {
    for (const ask of this.asks.values()) ask.done({ status: 0, parts: [] });
    for (const socket of this.sockets.values()) socket.closed();
    this.asks.clear();
    this.sockets.clear();
  }

  /** 앞으로 돌아왔다 — 뒤에 있는 동안 줄이 죽었어도 알 길이 늦으니, 조용했던 줄은 버리고 바로 다시 붙는다. */
  wakeUp(now = Date.now()) {
    if (this.over || (this.line && now - this.heardAt < QUIET / 2)) return;
    clearTimeout(this.retry);
    this.line?.close();
    this.line = null;
    this.wait = 500;
    this.connect();
  }

  frame(kind, at, body) {
    const out = new Uint8Array(5 + body.length);
    out[0] = kind;
    new DataView(out.buffer).setUint32(1, at);
    out.set(body, 5);
    this.send(out);
  }

  /** `{status, type, parts}`. 닿지 못했으면 status 가 0 이다. */
  async ask(method, path, query, body) {
    if (!this.open) await Promise.race([new Promise((go) => this.waiting.push(go)), new Promise((go) => setTimeout(go, 10000))]);
    if (!this.open) return { status: 0, parts: [] };
    const at = this.next++;
    const head = encode({ method, path, query: JSON.parse(query) });
    const said = new Uint8Array(4 + head.length + body.length);
    new DataView(said.buffer).setUint32(0, head.length);
    said.set(head, 4);
    said.set(body, 4 + head.length);
    return new Promise((done) => {
      this.asks.set(at, { status: 0, type: '', parts: [], done });
      this.frame(ASK, at, said);
    });
  }

  socket(path, query, hear, closed) {
    const at = this.next++;
    if (!this.open) { queueMicrotask(closed); return { send() {}, close() {} }; }
    this.sockets.set(at, { hear, closed });
    this.frame(SOCKET, at, encode({ path, query: JSON.parse(query) }));
    return {
      send: (data) => { if (this.sockets.has(at)) this.frame(typeof data === 'string' ? TEXT : BYTES, at, typeof data === 'string' ? encode(data) : data); },
      close: () => { if (this.sockets.delete(at)) this.frame(CLOSE, at, new Uint8Array()); },
    };
  }
}

if (globalThis.window) {
  // 같은 탭에서 새 링크를 누르면 `#` 뒤만 바뀌고 쪽은 그대로다. 새로 읽어야 새 링크로 붙는다.
  window.addEventListener('hashchange', () => location.reload());
  window.kasaShare = {
    link: () => readLink(location.hash) !== null,
    asked: () => location.hash.length > 1,
    start: (tell) => {
      const link = new ShareLink(readLink(location.hash), tell);
      document.addEventListener('visibilitychange', () => { if (!document.hidden) link.wakeUp(); });
      return link;
    },
  };
  // 손잡이가 선 뒤에 앱을 띄운다 — 앱은 켜지자마자 주소에 링크가 있는지 묻는다.
  const boot = document.createElement('script');
  boot.src = 'flutter_bootstrap.js';
  document.body.append(boot);
}
