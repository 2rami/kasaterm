// `node --test mobile/test/web` — 컴퓨터 쪽(lock.rs 의 the_schedule_matches_the_browser)과 같은 값이 나오는지 본다.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { agree, fromBase64, makeKey, pointOf, saidOf, schedule, toBase64 } from '../../web/share_lock.js';

const same = (byte, n) => new Uint8Array(n).fill(byte);
const hex = (bytes) => Buffer.from(bytes).toString('hex');

test('컴퓨터와 같은 열쇠를 뽑는다', async () => {
  const said = await saidOf('abc', same(4, 65), same(5, 65), [same(6, 65), same(7, 65)]);
  const { number } = await schedule(same(1, 64), same(2, 32), said);
  const root = await crypto.subtle.importKey('raw', same(1, 64), 'HKDF', false, ['deriveBits']);
  const info = new Uint8Array([...said, ...new TextEncoder().encode('computer')]);
  const bits = await crypto.subtle.deriveBits({ name: 'HKDF', hash: 'SHA-256', salt: same(2, 32), info }, root, 256);
  const key = await crypto.subtle.importKey('raw', bits, 'AES-GCM', false, ['encrypt']);
  const sealed = await crypto.subtle.encrypt({ name: 'AES-GCM', iv: new Uint8Array(12) }, key, new TextEncoder().encode('kasa'));
  assert.deepEqual([number, hex(new Uint8Array(sealed))], [63, '004d8f7127ea42a7ac4c33ca1e1db5710536f293']);
});

test('주소에 싣는 글자는 되돌아온다', () => {
  const bytes = crypto.getRandomValues(new Uint8Array(65));
  assert.deepEqual(fromBase64(toBase64(bytes)), bytes);
});

test('다른 열쇠를 든 폰은 다른 숫자를 본다', async () => {
  const [session, device, other, a, b] = await Promise.all([1, 2, 3, 4, 5].map(makeKey));
  const theirs = [await pointOf(a), await pointOf(b)];
  const link = { id: 'abc', linkKey: same(9, 32), session, theirs };
  const [one, two] = [await agree({ ...link, device }), await agree({ ...link, device: other })];
  const sealed = await one.seal(new Uint8Array([1]));
  assert.notDeepEqual(sealed, await two.seal(new Uint8Array([1])));
});
