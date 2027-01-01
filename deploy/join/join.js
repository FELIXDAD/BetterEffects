// No analytics or network requests. Only the application receives the fragment.
(() => {
  const zh = /^zh\b/i.test(navigator.language);
  const el = id => document.getElementById(id);
  document.documentElement.lang = zh ? "zh-CN" : "en";
  el("title").textContent = zh ? "加入共享工程" : "Join a shared project";
  el("install").textContent = zh ? "下载 BAE" : "Download BAE";
  const hash = location.hash;
  const valid = /^#v=1&project=[A-Za-z0-9_-]{1,64}&fp=[a-f0-9]{64}&ticket=[a-f0-9]{64}&via=[a-zA-Z0-9.:%\[\]-]{1,259}(?:,[a-zA-Z0-9.:%\[\]-]{1,259}){0,2}$/;
  if ("https://rimlight.studio/join".length + hash.length > 1024 || !valid.test(hash)) {
    el("hint").textContent = zh ? "邀请无效，请联系同事重新邀请。" : "This invitation is invalid. Ask for a new one.";
    return;
  }
  el("hint").textContent = zh ? "先装 BAE，装好再点一次这条链接。" : "Install BAE, then open the invitation link again.";
  const open = el("open");
  open.textContent = zh ? "打开 BAE" : "Open BAE";
  open.href = "bae://join" + hash;
  open.hidden = false;
  location.assign(open.href);
})();
