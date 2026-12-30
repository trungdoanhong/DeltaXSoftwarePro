"use strict";

const copy = {
  vi: {
    title: "Thiết lập Wi‑Fi",
    intro: "Chọn mạng Wi‑Fi cho Raspberry Pi rồi nhập mật khẩu của mạng đó.",
    network: "Mạng Wi‑Fi",
    choose: "Chọn mạng",
    manualOption: "Nhập tên mạng thủ công",
    manualName: "Tên mạng (SSID)",
    password: "Mật khẩu Wi‑Fi",
    show: "Hiện",
    hide: "Ẩn",
    showPassword: "Hiện mật khẩu",
    hidePassword: "Ẩn mật khẩu",
    join: "Kết nối",
    retry: "Thử lại",
    loading: "Đang tải danh sách mạng…",
    empty: "Bạn có thể nhập tên mạng nếu mạng chưa có trong danh sách.",
    failed: "Pi chưa kết nối được. Kiểm tra tên mạng, mật khẩu và tín hiệu rồi thử lại.",
    unavailable: "Không mở được trang thiết lập. Hãy kiểm tra điện thoại đang kết nối với DeltaX-Setup rồi thử lại.",
    cryptoUnavailable: "Không thể gửi mật khẩu an toàn trong cửa sổ này. Hãy mở http://192.168.4.1 trong Safari hoặc Chrome rồi thử lại.",
    invalidNetwork: "Tên mạng cần có từ 1 đến 32 byte.",
    invalidPassword: "Mật khẩu cần có từ 8 đến 63 byte.",
    expired: "Phiên thiết lập đã hết hạn. Hãy mở lại trang sau khi kết nối với DeltaX-Setup.",
    sending: "Đang gửi cấu hình…",
    received: "Pi đang thử kết nối. Điện thoại sẽ rời khỏi DeltaX-Setup.",
    handoff: "Chờ khoảng một phút. Nếu DeltaX-Setup xuất hiện lại, hãy kết nối vào đó để kiểm tra và thử lại.",
    verify: "DeltaX-Setup là mạng mở. Chỉ nhập mật khẩu khi bạn chắc chắn đang kết nối với Pi của mình.",
  },
  en: {
    title: "Wi‑Fi setup",
    intro: "Choose a Wi‑Fi network for the Raspberry Pi and enter its password.",
    network: "Wi‑Fi network",
    choose: "Choose a network",
    manualOption: "Enter network name manually",
    manualName: "Network name (SSID)",
    password: "Wi‑Fi password",
    show: "Show",
    hide: "Hide",
    showPassword: "Show password",
    hidePassword: "Hide password",
    join: "Connect",
    retry: "Try again",
    loading: "Loading network list…",
    empty: "You can enter the name of any network missing from the list.",
    failed: "The Pi could not connect. Check the network name, password and signal, then try again.",
    unavailable: "Setup did not load. Check that your phone is connected to DeltaX-Setup and try again.",
    cryptoUnavailable: "This window could not send the password securely. Open http://192.168.4.1 in Safari or Chrome and try again.",
    invalidNetwork: "The network name must contain 1 to 32 bytes.",
    invalidPassword: "The password must contain 8 to 63 bytes.",
    expired: "Setup has timed out. Reconnect to DeltaX-Setup and open this page again.",
    sending: "Sending Wi‑Fi settings…",
    received: "The Pi is trying to connect. Your phone will leave DeltaX-Setup.",
    handoff: "Wait about a minute. If DeltaX-Setup appears again, join it to check the result and try again.",
    verify: "DeltaX-Setup is an open network. Enter a password only when you are sure you have joined your own Pi.",
  },
};

const form = document.getElementById("join-form");
const languageButton = document.getElementById("language");
const network = document.getElementById("network");
const manualField = document.getElementById("manual-field");
const manualName = document.getElementById("manual-name");
const password = document.getElementById("password");
const visibility = document.getElementById("visibility");
const submit = document.getElementById("submit");
const notice = document.getElementById("notice");
const retry = document.getElementById("retry");
const handoff = document.getElementById("handoff");

const encoder = new TextEncoder();
let language = "vi";
let setup;
let expiresAt = 0;
let currentNotice;
let currentError;

function text(key) {
  return copy[language][key];
}

function setNotice(message, error = false) {
  currentNotice = message;
  currentError = error;
  notice.textContent = message ? text(message) : "";
  notice.dataset.error = String(error);
}

function updateVisibility() {
  const showing = password.type === "text";
  visibility.textContent = text(showing ? "hide" : "show");
  visibility.setAttribute("aria-label", text(showing ? "hidePassword" : "showPassword"));
}

function renderLanguage() {
  document.documentElement.lang = language;
  document.title = text("title") + " · Delta X";
  languageButton.lang = language === "vi" ? "en" : "vi";
  languageButton.textContent = language === "vi" ? "English" : "Tiếng Việt";
  for (const element of document.querySelectorAll("[data-text]")) {
    element.textContent = text(element.dataset.text);
  }
  updateVisibility();
  setNotice(currentNotice, currentError);
}

function updateNetwork() {
  const manual = network.value === "manual";
  manualField.hidden = !manual;
  manualName.required = manual;
}

function renderNetworks(networks) {
  for (const option of network.querySelectorAll("[data-discovered]")) {
    option.remove();
  }
  // Build labels as text because an access point controls its SSID.
  for (const [index, item] of networks.entries()) {
    const option = document.createElement("option");
    option.value = String(index);
    option.dataset.discovered = "";
    option.textContent = item.ssid;
    if (Number.isFinite(item.signal)) {
      option.textContent += "  ·  " + Math.round(item.signal) + "%";
    }
    network.insertBefore(option, network.options[network.options.length - 1]);
  }
  if (!networks.length) {
    network.value = "manual";
  }
  updateNetwork();
}

function closeForm(message, error, showRetry) {
  form.hidden = true;
  handoff.hidden = true;
  retry.hidden = !showRetry;
  setNotice(message, error);
}

async function loadSetup() {
  setup = undefined;
  form.hidden = true;
  retry.hidden = true;
  handoff.hidden = true;
  setNotice("loading");
  try {
    const response = await fetch("/api/setup", { cache: "no-store" });
    if (!response.ok) throw new Error();
    setup = await response.json();
    if (!Array.isArray(setup.networks) || typeof setup.key !== "string" ||
        typeof setup.token !== "string" || !Number.isFinite(setup.remaining)) {
      throw new Error();
    }
  } catch {
    closeForm("unavailable", true, true);
    return;
  }

  if (setup.remaining <= 0) {
    closeForm("expired", true, true);
    return;
  }
  try {
    await window.sodium.ready;
    if (typeof window.sodium.crypto_box_seal !== "function") throw new Error();
  } catch {
    closeForm("cryptoUnavailable", true, true);
    return;
  }

  expiresAt = Date.now() + setup.remaining * 1000;
  network.value = "";
  form.reset();
  password.type = "password";
  updateVisibility();
  renderNetworks(setup.networks);
  form.hidden = false;
  submit.disabled = false;
  setNotice(setup.failed ? "failed" : setup.networks.length ? "" : "empty", Boolean(setup.failed));
}

async function join(event) {
  event.preventDefault();
  if (!setup || submit.disabled) return;
  if (Date.now() >= expiresAt) {
    closeForm("expired", true, true);
    return;
  }
  const ssid = network.value === "manual" ? manualName.value : setup.networks[Number(network.value)]?.ssid;
  const ssidLength = ssid ? encoder.encode(ssid).length : 0;
  if (ssidLength < 1 || ssidLength > 32 || ssid.includes("\0")) {
    setNotice("invalidNetwork", true);
    return;
  }
  const passwordLength = encoder.encode(password.value).length;
  if (passwordLength < 8 || passwordLength > 63 || password.value.includes("\0")) {
    setNotice("invalidPassword", true);
    password.focus();
    return;
  }

  submit.disabled = true;
  setNotice("sending");
  let box;
  try {
    const sodium = window.sodium;
    const base64 = sodium.base64_variants.ORIGINAL;
    const plaintext = encoder.encode(JSON.stringify({ ssid, password: password.value }));
    try {
      const key = sodium.from_base64(setup.key, base64);
      box = sodium.to_base64(sodium.crypto_box_seal(plaintext, key), base64);
    } finally {
      plaintext.fill(0);
      password.value = "";
      password.type = "password";
      updateVisibility();
    }
  } catch {
    closeForm("cryptoUnavailable", true, true);
    return;
  }

  try {
    const response = await fetch("/api/join", {
      method: "POST",
      cache: "no-store",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ token: setup.token, box }),
    });
    if (response.status === 409 || response.status === 410) {
      closeForm("expired", true, true);
      return;
    }
    if (response.status !== 202 || !(await response.json()).ok) throw new Error();
  } catch {
    closeForm("unavailable", true, true);
    return;
  }
  closeForm("received", false, false);
  handoff.hidden = false;
}

languageButton.addEventListener("click", () => {
  language = language === "vi" ? "en" : "vi";
  renderLanguage();
});
network.addEventListener("change", updateNetwork);
visibility.addEventListener("click", () => {
  password.type = password.type === "password" ? "text" : "password";
  updateVisibility();
});
form.addEventListener("submit", join);
retry.addEventListener("click", loadSetup);
renderLanguage();
loadSetup();
