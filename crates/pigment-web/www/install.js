(() => {
  const get = id => document.getElementById(id);
  const menu = get("menus");
  const light = get("rail");
  function panel(target, open) {
    target.classList.toggle("expanded", open);
    get(target === menu ? "menu-toggle" : "light-toggle").setAttribute("aria-expanded",String(open));
  }
  for (const [id,target] of [["menu-toggle",menu],["light-toggle",light]]) {
    get(id).onclick = () => {
      panel(target === menu ? light : menu,false);
      panel(target,!target.classList.contains("expanded"));
    };
  }
  document.addEventListener("pointerdown", e => {
    if (!e.target.closest("#menus,#menu-toggle")) panel(menu,false);
    if (!e.target.closest("#rail,#light-toggle")) panel(light,false);
  });
  menu.addEventListener("click", e => {
    if (e.target.closest("button,a")) panel(menu,false);
  });
  document.addEventListener("keydown", e => {
    if (e.key === "Escape") { panel(menu,false); panel(light,false); }
  });

  let prompt;
  window.addEventListener("beforeinstallprompt", e => {
    e.preventDefault();
    prompt = e;
  });
  get("install").onclick = async () => {
    if (!prompt) return get("install-info").showModal();
    const request = prompt;
    prompt = null;
    try { await request.prompt(); } catch { get("install-info").showModal(); }
  };
  const status = get("offline-status");
  function unavailable() {
    status.textContent = "Offline painting unavailable. Connect over HTTPS and reload to try again.";
  }
  if (!("serviceWorker" in navigator)) return unavailable();
  navigator.serviceWorker.register("./sw.js").then(registration => {
    const worker = registration.installing;
    worker?.addEventListener("statechange", () => {
      if (worker.state === "redundant" && !registration.active) unavailable();
    });
    return navigator.serviceWorker.ready;
  }).then(() => {
    status.textContent = "The painter is ready offline on this device.";
  }).catch(unavailable);
})();
