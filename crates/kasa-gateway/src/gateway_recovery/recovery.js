"use strict";

const fragment = new URLSearchParams(window.location.hash.slice(1));
const resetToken = fragment.get("reset");
const verifyToken = fragment.get("verify");
if (window.location.hash) {
  window.history.replaceState(null, "", window.location.pathname);
}
window.addEventListener("hashchange", () => {
  if (window.location.hash) window.location.reload();
});

const mode = resetToken ? "reset" : verifyToken ? "verify" : "request";
const form = document.getElementById(mode);
const message = document.getElementById("message");
const heading = document.getElementById("heading");
const description = document.getElementById("description");

if (mode === "reset") {
  heading.textContent = "비밀번호 재설정";
  description.textContent = "새 비밀번호를 정하면 연결된 기기는 다시 로그인해야 해요.";
} else if (mode === "verify") {
  heading.textContent = "복구 이메일 확인";
  description.textContent = "이 주소를 KASA 계정의 복구 이메일로 등록해요.";
}
form.hidden = false;

const successes = {
  request: "등록한 복구 이메일이 있으면 재설정 링크를 보냈어요. 받은편지함을 확인해 주세요.",
  reset: "비밀번호를 바꿨어요. KASA 앱에서 새 비밀번호로 로그인해 주세요.",
  verify: "복구 이메일을 등록했어요. 이 주소로 비밀번호를 재설정할 수 있어요.",
};

function tell(text) {
  message.textContent = text;
  message.hidden = false;
}

form.addEventListener("submit", async event => {
  event.preventDefault();
  const fields = new FormData(form);
  if (mode === "reset" && fields.get("password") !== fields.get("again")) {
    tell("새 비밀번호 두 칸이 달라요.");
    return;
  }
  const payload = mode === "request" ? { login: fields.get("login") }
    : mode === "verify" ? { token: verifyToken }
    : { token: resetToken, password: fields.get("password") };
  const button = form.querySelector("button");
  button.disabled = true;
  try {
    const response = await fetch(`/relay/recovery/${mode}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(payload),
      cache: "no-store",
    });
    const data = await response.json();
    if (response.ok && data.ok) {
      form.reset();
      form.hidden = true;
      tell(successes[mode]);
    } else if (data.error === "invalid_link") {
      form.reset();
      tell("이미 사용했거나 만료된 링크예요. KASA 앱에서 새 링크를 받아 주세요.");
    } else if (data.error === "weak_password") {
      tell("비밀번호는 8자 이상으로 입력해 주세요.");
    } else if (response.status === 429) {
      tell("시도가 많았어요. 잠시 뒤 다시 시도해 주세요.");
    } else {
      tell("요청을 마치지 못했어요. 잠시 뒤 다시 시도해 주세요.");
    }
  } catch {
    tell("서버에 연결하지 못했어요. 네트워크를 확인해 주세요.");
  } finally {
    button.disabled = false;
  }
});
