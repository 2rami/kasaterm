import assert from 'node:assert/strict';
import { test } from 'node:test';
import { agree, fromBase64, makeKey, pointOf, saidOf, toBase64 } from '../../web/share_lock.js';
import { phoneName, readLink, ShareLink } from '../../web/share_link.js';

const id = 'B'.repeat(43);
const key = 'A'.repeat(43);
const encode = (value) => new TextEncoder().encode(JSON.stringify(value));
const decode = (bytes) => JSON.parse(new TextDecoder().decode(bytes));

test('링크는 공용 중계로만 붙는다', () => {
  assert.equal(readLink(`#aps1-1.${id}.${key}`).relay, 'https://aps1-1.relay.n0.iroh.link/');
  for (const wrong of [`evil.com.${id}.${key}`, `evil/x.${id}.${key}`, `a@b.${id}.${key}`, `a:1.${id}.${key}`, `a.${id}`, `a.${id}.short`, `a.short.${key}`, '', '/', 'a.b.c', `-a.${id}.${key}`]) {
    assert.equal(readLink(`#${wrong}`), null, wrong);
  }
});

test('폰 이름을 사람 말로 적는다', () => {
  assert.equal(phoneName('Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X) Version/19.0 Mobile Safari/604.1'), '아이폰 · 사파리');
  assert.equal(phoneName('Mozilla/5.0 (Linux; Android 15) Chrome/140 Mobile Safari/537'), '안드로이드 · 크롬');
});

/** 컴퓨터 노릇. 보내는 열쇠와 받는 열쇠가 폰과 반대라 폰의 열쇠 뽑기를 그대로 흉내 낸다. */
class Desk {
  static all = [];
  constructor() { this.out = 0n; this.in = 0n; this.heard = []; this.box = []; Desk.all.push(this); }
  put(bytes) { this.box.push(bytes); this.wake?.(); }
  async recv() {
    while (!this.box.length) { if (this.closed) throw new Error('closed'); await new Promise((go) => { this.wake = go; }); }
    return this.box.shift();
  }
  close() { this.closed = true; this.wake?.(); }
  async send(data) {
    if (!this.opener) {
      const hello = decode(data);
      const [a, b] = [await makeKey(), await makeKey()];
      const theirs = [await pointOf(a), await pointOf(b)];
      const [session, device] = [fromBase64(hello.session), fromBase64(hello.device)];
      const mix = async (pair, point) => new Uint8Array(await crypto.subtle.deriveBits({ name: 'ECDH', public: await crypto.subtle.importKey('raw', point, { name: 'ECDH', namedCurve: 'P-256' }, false, []) }, pair.privateKey, 256));
      const secret = new Uint8Array([...await mix(a, session), ...await mix(b, device)]);
      const said = await saidOf(id, session, device, theirs);
      const root = await crypto.subtle.importKey('raw', secret, 'HKDF', false, ['deriveBits']);
      const draw = (label) => crypto.subtle.deriveBits({ name: 'HKDF', hash: 'SHA-256', salt: fromBase64(key), info: new Uint8Array([...said, ...new TextEncoder().encode(label)]) }, root, 256);
      this.opener = await crypto.subtle.importKey('raw', await draw('phone'), 'AES-GCM', false, ['decrypt']);
      this.sealer = await crypto.subtle.importKey('raw', await draw('computer'), 'AES-GCM', false, ['encrypt']);
      this.device = hello.device;
      return this.put(encode({ keys: theirs.map(toBase64) }));
    }
    const iv = new Uint8Array(12);
    new DataView(iv.buffer).setBigUint64(4, this.in++);
    this.heard.push(new Uint8Array(await crypto.subtle.decrypt({ name: 'AES-GCM', iv }, this.opener, data)));
  }
  async say(kind, at, body) {
    const plain = new Uint8Array(5 + body.length);
    plain[0] = kind;
    new DataView(plain.buffer).setUint32(1, at);
    plain.set(body, 5);
    const iv = new Uint8Array(12);
    new DataView(iv.buffer).setBigUint64(4, this.out++);
    this.put(new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv }, this.sealer, plain)));
  }
}

const until = async (check) => { for (let i = 0; i < 400; i++) { if (check()) return; await new Promise((go) => setTimeout(go, 5)); } assert.fail('기다려도 안 왔다'); };

test('묻고 답을 모으고, 끊기면 같은 열쇠로 다시 붙는다', async () => {
  const seen = [];
  const link = new ShareLink(readLink(`#aps1-1.${id}.${key}`), (text) => seen.push(JSON.parse(text)), { device: await makeKey(), reach: async () => new Desk(), phone: '시험' });
  await until(() => Desk.all[0]?.heard.length === 1);
  const desk = Desk.all[0];
  assert.deepEqual(decode(desk.heard[0]), { phone: '시험' });
  await desk.say(0, 0, encode({ state: 'waiting', number: 11 }));
  await until(() => seen.length === 1);
  // 컴퓨터가 보낸 숫자가 아니라 제 열쇠에서 뽑은 숫자를 띄운다.
  assert.ok(seen[0].state === 'waiting' && seen[0].number >= 10 && seen[0].number <= 99);
  const asked = link.ask('GET', 'term/panes', '{"a":"1"}', new Uint8Array());
  assert.equal(desk.heard.length, 1, '허락 전에 물음을 보냈다');
  await desk.say(0, 0, encode({ state: 'open' }));
  await until(() => desk.heard.length === 2);
  const said = desk.heard[1];
  const at = new DataView(said.buffer).getUint32(1);
  assert.deepEqual([said[0], decode(said.subarray(9, 9 + new DataView(said.buffer).getUint32(5)))], [1, { method: 'GET', path: 'term/panes', query: { a: '1' } }]);
  await desk.say(6, at, encode({ status: 200, type: 'application/json' }));
  await desk.say(7, at, encode([1]));
  await desk.say(8, at, new Uint8Array());
  const answer = await asked;
  assert.deepEqual([answer.status, decode(answer.parts[0])], [200, [1]]);

  let gone = 0;
  const heard = [];
  link.socket('term/ws', '{"pane":"%1"}', (text) => heard.push(text), () => gone++);
  await until(() => desk.heard.length === 3);
  await desk.say(3, new DataView(desk.heard[2].buffer).getUint32(1), encode('줄'));
  await until(() => heard.length === 1);
  desk.close();
  await until(() => Desk.all.length === 2 && Desk.all[1].device);
  assert.equal(gone, 1);
  assert.equal(Desk.all[1].device, desk.device);
  assert.ok(seen.some((state) => state.state === 'lost'));
  await until(() => Desk.all[1].heard.length === 1);
  await Desk.all[1].say(0, 0, encode({ state: 'over', why: 'closed' }));
  await until(() => link.over === 'closed');
  await new Promise((go) => setTimeout(go, 700));
  assert.equal(Desk.all.length, 2, '닫힌 링크에 다시 붙었다');
});

test('문이 없는 링크는 얼마쯤 걸어 본 뒤 닫혔다고 말하고, 문이 서면 다시 연다', async () => {
  const seen = [];
  let door = null;
  const link = new ShareLink(readLink(`#aps1-1.${id}.${key}`), (text) => seen.push(JSON.parse(text)), { device: await makeKey(), reach: async () => { if (!door) throw new Error('no door'); return door; }, phone: '시험' });
  await until(() => seen.length >= 1);
  assert.equal(seen[0].state, 'lost');
  link.lostAt = Date.now() - 16_000;
  await until(() => seen.some((state) => state.why === 'gone'));
  door = new Desk();
  await until(() => door.heard.length === 1);
  await door.say(0, 0, encode({ state: 'open' }));
  await until(() => seen.at(-1).state === 'open');
  link.finish('closed');
});
