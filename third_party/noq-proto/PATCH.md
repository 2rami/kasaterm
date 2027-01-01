# noq-proto 1.7.0 + 수정 하나

crates.io 의 `noq-proto` 1.7.0 소스에 아래 수정만 더했다. `benches/` 는 뺐다.

- `Connection::discard_space`: `PathId::ZERO` 가 먼저 닫혀 사라진 뒤 HANDSHAKE_DONE 이 늦게 오면
  패닉하던 것을, 열쇠와 보낸 패킷만 버리고 지나가게 했다. 이 패닉은 연결 잠금을 오염시켜 뒤이은
  소멸자에서 한 번 더 터지므로 앱 전체가 내려간다.
- 시험: `late_handshake_done_after_path_zero_discarded`

원본 이슈는 https://github.com/n0-computer/noq/issues/904 다. 고친 버전이 나오면 `iroh` 와 함께 올리고
이 폴더와 루트 `Cargo.toml` 의 `[patch.crates-io]`·`exclude` 줄을 지운다.

시험: `cargo test --manifest-path third_party/noq-proto/Cargo.toml --lib`
