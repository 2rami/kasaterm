// 링크로 여는 화면의 자물쇠 — 컴퓨터 쪽 짝은 crates/kasa-remote/src/share/lock.rs 다. 순서와 이름표가 한 글자라도 다르면 안 열린다.
const PROTOCOL = new TextEncoder().encode('kasa-share/1');
const CURVE = { name: 'ECDH', namedCurve: 'P-256' };
const text = (value) => new TextEncoder().encode(value);

const join = (...parts) => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  parts.reduce((at, p) => (out.set(p, at), at + p.length), 0);
  return out;
};

export const toBase64 = (bytes) => btoa(String.fromCharCode(...bytes)).replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');
export const fromBase64 = (value) => Uint8Array.from(atob(value.replaceAll('-', '+').replaceAll('_', '/')), (c) => c.charCodeAt(0));

/** 꺼낼 수 없는 열쇠를 만든다 — 이 쪽의 코드도 값을 읽지 못하고 쓰기만 한다. */
export const makeKey = () => crypto.subtle.generateKey(CURVE, false, ['deriveBits']);
export const pointOf = async (pair) => new Uint8Array(await crypto.subtle.exportKey('raw', pair.publicKey));

const mix = async (pair, theirs) => {
  const point = await crypto.subtle.importKey('raw', theirs, CURVE, false, []);
  return new Uint8Array(await crypto.subtle.deriveBits({ name: 'ECDH', public: point }, pair.privateKey, 256));
};

export async function schedule(secret, linkKey, said) {
  const root = await crypto.subtle.importKey('raw', secret, 'HKDF', false, ['deriveBits']);
  const draw = async (label) => new Uint8Array(await crypto.subtle.deriveBits(
    { name: 'HKDF', hash: 'SHA-256', salt: linkKey, info: join(said, text(label)) }, root, 256));
  const way = async (label, use) => crypto.subtle.importKey('raw', await draw(label), 'AES-GCM', false, [use]);
  const number = await draw('number');
  return {
    seal: counter(await way('phone', 'encrypt'), 'encrypt'),
    open: counter(await way('computer', 'decrypt'), 'decrypt'),
    number: 10 + (((number[0] << 8) | number[1]) % 90),
  };
}

export async function saidOf(id, session, device, theirs) {
  const all = join(PROTOCOL, new Uint8Array([id.length]), text(id), session, device, ...theirs);
  return new Uint8Array(await crypto.subtle.digest('SHA-256', all));
}

export async function agree({ id, linkKey, session, device, theirs }) {
  const secret = join(await mix(session, theirs[0]), await mix(device, theirs[1]));
  return schedule(secret, linkKey, await saidOf(id, await pointOf(session), await pointOf(device), theirs));
}

// 번호는 부른 순서대로 매긴다. 잠그는 일은 비동기라, 차례를 지키는 것은 부르는 쪽(share_link.js)의 줄이다.
function counter(key, use) {
  let next = 0n;
  return async (bytes) => {
    const iv = new Uint8Array(12);
    new DataView(iv.buffer).setBigUint64(4, next++);
    return new Uint8Array(await crypto.subtle[use]({ name: 'AES-GCM', iv }, key, bytes));
  };
}
