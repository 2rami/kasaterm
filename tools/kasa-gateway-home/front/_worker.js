// 관문 앞의 서울 지점 통로. 프록시를 켠 이름은 국내 통신사에서 홍콩이나 미국 지점으로 붙지만 pages.dev 는 서울 지점으로 붙는다.
// 여기서 터널(집 맥북도 서울 지점에 붙어 있다)로 바로 넘긴다. 내용은 고치지 않고, 보관하지 않는다.
export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    const from = url.host;
    url.protocol = 'https:';
    url.host = env.ORIGIN;
    const headers = new Headers(request.headers);
    // 관문은 이 열쇠가 맞을 때만 접속자 주소를 믿는다. 접속자가 보낸 같은 이름의 값은 덮인다.
    headers.set('x-kasa-front', env.FRONT_KEY || '');
    headers.set('x-kasa-client-ip', request.headers.get('cf-connecting-ip') || '');
    headers.set('x-forwarded-host', from);
    return fetch(new Request(url, { method: request.method, headers, body: request.body, redirect: 'manual' }), { cf: { cacheTtl: 0, cacheEverything: false } });
  },
};
