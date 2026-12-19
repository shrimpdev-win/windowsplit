(() => {
  "use strict";
  const $ = id => document.getElementById(id);
  const send = (action, params = {}) => window.ipc.postMessage(JSON.stringify({ action, ...params }));
  const languages = [...$("languages").querySelectorAll("button")];
  const stages = ["verify", "install", "options"];
  let data, lang, screen, error, stage, busy = false;
  const choices = { desktop: false, autostart: false };
  const t = key => data.translations[lang]["setup_" + key];
  const text = (id, value) => { $(id).textContent = value; };

  function appearance(dark) {
    document.documentElement.dataset.theme = dark ? "dark" : "light";
  }

  function licenseText(source) {
    const terms = $("terms");
    for (const part of source.split(/(\r?\n(?:[ \t]*\r?\n)+)/)) {
      if (!part.trim()) {
        terms.append(document.createTextNode(part));
        continue;
      }
      const block = document.createElement("span");
      block.className = part.length < 95 && /^\s{4,}/.test(part) ? "section" : "paragraph";
      block.textContent = part;
      terms.append(block);
    }
  }

  function draw() {
    const { info, version } = data;
    const fresh = info.mode === "new";
    const start = screen === "start";
    const license = screen === "license";
    const progress = screen === "progress";
    const done = screen === "done";
    const downgrade = screen === "downgrade";
    const failed = screen === "error";
    const retry = failed ? error.retry : "";
    const active = done || retry === "launch" ? 2 : progress || retry === "options" ? 1 : 0;
    const tag = "v" + version;
    const updateTag = "v" + info.installed + " → " + version;
    document.documentElement.lang = lang;
    document.title = t("title");
    document.body.dataset.state = screen;
    document.body.dataset.hero = done ? "done" : progress ? "busy" : failed || downgrade ? "error" : "ready";
    $("languages").setAttribute("aria-label", t("languages"));
    for (const button of languages) button.setAttribute("aria-pressed", button.lang === lang);
    [...$("steps").children].forEach((dot, i) => dot.classList.toggle("active", i === active));
    $("steps").setAttribute("aria-label", t(["prepare", "working", "complete"][active]));
    $("close").disabled = busy;
    $("close").setAttribute("aria-label", t("close"));
    $("close").title = t("close");
    $("content").hidden = license;
    $("license").hidden = !license;
    $("start").hidden = !start;
    $("meta").hidden = !start;
    $("message").hidden = start || license;
    $("actions").hidden = progress;
    $("progress").hidden = !progress;
    $("secondary").hidden = !(done || (failed && retry !== "none"));
    $("primary").disabled = $("secondary").disabled = busy;
    text("secondary", t("close"));
    text("licenseTitle", t("license"));
    $("back").querySelector("span").textContent = t("back");
    $("licenseLink").setAttribute("aria-label", t("license") + " GPL-3.0-only");
    if (info.install_dir) text("destPath", info.install_dir);
    $("destination").title = t("folder") + " · " + $("destPath").textContent.trim();

    let primary = "close", title, description, label = tag;
    if (start) {
      text("brand", data.translations[lang].app);
      text("version", info.mode === "update" ? updateTag : tag);
      text("subtitle", t(fresh ? "tagline" : "preserve"));
      $("subtitle").classList.toggle("protected", !fresh);
      for (const key of Object.keys(choices)) {
        $(key).setAttribute("aria-checked", choices[key]);
        $(key).querySelector("span").textContent = t(key === "desktop" ? "shortcuts" : "startup");
      }
      primary = fresh ? "install" : info.mode;
    } else if (progress) {
      const index = stages.indexOf(stage);
      label = (index + 1) + " / 3";
      title = t("working");
      description = t(stage === "install" ? "installing" : stage);
      $("bar").setAttribute("aria-label", title);
      $("bar").setAttribute("aria-valuenow", index + 1);
      [...$("phases").children].forEach((row, i) => {
        row.textContent = t(["check_step", "install", "options_step"][i]);
        if (i === index) row.setAttribute("aria-current", "step");
        else row.removeAttribute("aria-current");
      });
    } else if (done) {
      title = t(fresh ? "complete" : info.mode === "reinstall" ? "reinstalled" : "updated");
      description = t(fresh ? "open_hint" : "preserve");
      primary = "run";
    } else if (downgrade) {
      label = "v" + info.installed;
      title = t("newer");
      description = t("keep_version");
    } else if (failed) {
      title = t(retry === "launch" ? "launch_error" : retry === "options" ? "partial" : "error");
      description = t(retry === "launch" ? "launch_hint" : error.reason);
      if (retry !== "none") primary = retry === "options" ? "retry_options" : "retry";
    }
    if (title) {
      $("notice").setAttribute("role", failed || downgrade ? "alert" : "status");
      $("notice").setAttribute("aria-live", failed || downgrade ? "assertive" : "polite");
      text("label", label);
      text("title", title);
      text("description", description);
    }
    $("primary").querySelector("span").textContent = t(primary);
    $("primary").querySelector("svg").toggleAttribute("hidden", primary === "close");
  }

  function show(next) {
    const follow = document.activeElement !== document.body && !languages.includes(document.activeElement);
    screen = next;
    draw();
    if (follow) $(next === "progress" ? "notice" : next === "license" ? "back" : "primary").focus();
  }

  function begin(action) {
    if (busy) return;
    busy = true;
    stage = action === "retryOptions" ? "options" : "verify";
    if (action === "launch") draw();
    else show("progress");
    send(action, action === "install" ? choices : {});
  }

  function back() {
    show("start");
    $("licenseLink").focus();
  }

  window.setupUpdate = message => {
    if (message.event === "init" && !data) {
      data = message;
      lang = data.info.lang;
      appearance(data.dark);
      choices.desktop = data.info.desktop;
      choices.autostart = data.info.autostart;
      licenseText(data.license);
      show(data.info.mode === "downgrade" ? "downgrade" : "start");
      send("mounted");
    } else if (message.event === "theme") {
      appearance(message.dark);
    } else if (message.event === "progress" && stages.includes(message.stage)) {
      busy = true;
      stage = message.stage;
      show("progress");
    } else if (message.event === "done") {
      busy = false;
      show("done");
    } else if (message.event === "error") {
      busy = false;
      error = message;
      show("error");
    }
  };

  for (const button of languages) {
    button.onclick = () => { lang = button.lang; draw(); };
  }
  for (const key of Object.keys(choices)) {
    $(key).onclick = () => {
      if (!busy && screen === "start") {
        choices[key] = !choices[key];
        draw();
      }
    };
  }
  $("close").onclick = $("secondary").onclick = () => { if (!busy) send("close"); };
  $("primary").onclick = () => {
    if (busy) return;
    if (screen === "start") begin("install");
    else if (screen === "done") begin("launch");
    else if (screen === "error" && error.retry !== "none") begin(error.retry === "options" ? "retryOptions" : error.retry);
    else send("close");
  };
  $("licenseLink").onclick = () => { show("license"); $("terms").scrollTop = 0; };
  $("back").onclick = back;
  document.addEventListener("keydown", event => {
    if (event.key === "Escape" || (event.altKey && event.key === "F4")) {
      event.preventDefault();
      if (busy || event.repeat) return;
      if (screen === "license" && event.key === "Escape") back();
      else send("close");
    } else if (event.key === "Enter" && event.target === document.body && !busy && screen !== "license") {
      event.preventDefault();
      if (!event.repeat) $("primary").click();
    }
  });
  document.addEventListener("mousedown", event => {
    if (event.button === 0 && event.target.closest("[data-drag]") && !event.target.closest("button")) {
      event.preventDefault();
      send("drag");
    }
  });
  for (const type of ["contextmenu", "dragstart", "dragover", "drop"]) {
    document.addEventListener(type, event => event.preventDefault());
  }
  matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => send("theme"));
  send("ready");
})();
