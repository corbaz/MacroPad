// MacroPad panel UI. Presentation only: every action is delegated to a Tauri
// command and this file just renders the state those commands return.

// Outside the app (for example when previewing the panel in a browser) a small
// stand-in provides sample data so the design can be checked without Rust.
const { invoke, listen, convertFileSrc } =
  window.__TAURI__?.core && window.__TAURI__.event
    ? { ...window.__TAURI__.core, ...window.__TAURI__.event }
    : createPreviewBridge();

function createPreviewBridge() {
  const preview = {
    version: "preview",
    tabs: [
      { id: "home", label: "Home" },
      { id: "internet", label: "Internet" },
      { id: "system", label: "System" },
      { id: "macros", label: "Macros" },
      { id: "config", label: "Config" },
    ],
    slots_per_tab: 6,
    buttons: [
      { tab: "home", slot: 0, title: "Volume -", icon: null, action: { type: "volume_down" } },
      { tab: "home", slot: 1, title: "Volume +", icon: null, action: { type: "volume_up" } },
      { tab: "home", slot: 2, title: "Mute", icon: null, action: { type: "mute" } },
      { tab: "internet", slot: 0, title: "Chrome", icon: null, action: { type: "launch", target: "chrome.exe" } },
      { tab: "internet", slot: 1, title: "Firefox", icon: null, action: { type: "launch", target: "firefox.exe" } },
      { tab: "internet", slot: 2, title: "YouTube", icon: null, action: { type: "url", url: "https://youtube.com" } },
      { tab: "system", slot: 0, title: "Notepad", icon: null, action: { type: "launch", target: "notepad.exe" } },
    ],
    audio: {
      steps: 7,
      muted: false,
      outputs: [
        { id: "0", name: "Speakers (Monitor Audio)", is_default: true },
        { id: "1", name: "Headphones (Bluetooth)", is_default: false },
        { id: "2", name: "TV (HDMI)", is_default: false },
      ],
    },
  };
  return {
    invoke: async (command) => (command === "get_state" ? preview : undefined),
    listen: () => () => {},
    convertFileSrc: (path) => path,
  };
}

const VOLUME_STEPS = 10;
const SLOTS_PER_TAB = 6;
const HINTS = {
  home: "Click a key to run it. Drag the knob to set the volume.",
  internet: "Click a key to run it. Drop a desktop shortcut onto an empty key.",
  system: "Click a key to run it. Drop a desktop shortcut onto an empty key.",
  macros: "Macros run a sequence of actions. They are configured from the Config panel.",
  config: "Pick a key, describe what it runs and save. Choose where the sound plays out.",
};

// Top and bottom colour of each key, cycling through the grid like a Stream Deck.
const KEY_COLOURS = [
  ["#1f8fc4", "#0c3d63"],
  ["#7a4ee6", "#3b1b8a"],
  ["#e0437c", "#7a1840"],
  ["#f0a02a", "#8a4d05"],
  ["#2fb071", "#125c39"],
  ["#3f6fe0", "#1b2f7a"],
];

const BUILTIN_ICONS = {
  volume_up: '<path d="M4 9.5v5h3.5l4.5 4v-13l-4.5 4H4z"/><path d="M15.5 9.5a3.5 3.5 0 0 1 0 5"/><path d="M18 7a7 7 0 0 1 0 10"/><path d="M17 3.5v3M15.5 5h3"/>',
  volume_down: '<path d="M4 9.5v5h3.5l4.5 4v-13l-4.5 4H4z"/><path d="M15.5 9.5a3.5 3.5 0 0 1 0 5"/><path d="M15.5 5h3"/>',
  mute: '<path d="M4 9.5v5h3.5l4.5 4v-13l-4.5 4H4z"/><path d="M15.5 9.5l5 5M20.5 9.5l-5 5"/>',
};

const state = {
  version: "",
  tabs: [],
  buttons: [],
  audio: { steps: 0, muted: false, outputs: [] },
};
let currentTab = "home";
const editing = { tab: "internet", slot: 0 };

const body = document.getElementById("body");
const tabs = document.getElementById("tabs");
const toast = document.getElementById("toast");
let toastTimer = null;

function buttonAt(tab, slot) {
  return state.buttons.find((button) => button.tab === tab && button.slot === slot);
}

function show(message, isError = false) {
  toast.textContent = message;
  toast.classList.toggle("is-error", isError);
  toast.classList.add("is-visible");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toast.classList.remove("is-visible"), 2800);
}

async function run(command, args, successMessage) {
  try {
    const result = await invoke(command, args);
    if (result && Array.isArray(result.buttons)) Object.assign(state, result);
    render();
    if (successMessage) show(successMessage);
    return result;
  } catch (error) {
    show(String(error), true);
    return null;
  }
}

// ---------- Rendering ----------

function render() {
  renderScreen();
  renderTabs();
  renderBody();
  document.getElementById("version").textContent = `v${state.version}`;
  document.getElementById("footer-hint").textContent = HINTS[currentTab] ?? "";
}

function renderScreen() {
  const { steps, muted, outputs } = state.audio;
  const meter = document.getElementById("meter");
  meter.replaceChildren(
    ...Array.from({ length: VOLUME_STEPS }, (_, index) => {
      const segment = document.createElement("span");
      segment.className = `seg${index < steps ? " on" : ""}`;
      return segment;
    }),
  );
  document.getElementById("volume-label").textContent = muted
    ? "Muted"
    : `Volume ${steps}/${VOLUME_STEPS}`;
  document.getElementById("mute-label").textContent = muted ? "Sound off" : "Sound on";
  document.getElementById("output-name").textContent =
    outputs.find((device) => device.is_default)?.name ?? "No output";
  document.getElementById("screen").classList.toggle("is-muted", muted);
}

function renderTabs() {
  tabs.replaceChildren(
    ...state.tabs.map((tab) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = `tab${tab.id === currentTab ? " is-active" : ""}`;
      button.textContent = tab.label;
      button.addEventListener("click", () => {
        currentTab = tab.id;
        render();
      });
      return button;
    }),
  );
}

function monogram(title) {
  const letters = title
    .trim()
    .split(/\s+/)
    .slice(0, 2)
    .map((word) => word[0] ?? "")
    .join("")
    .toUpperCase();
  return letters || "?";
}

function keyElement(slot) {
  const socket = document.createElement("div");
  socket.className = "socket";
  socket.dataset.slot = String(slot);

  const button = buttonAt(currentTab, slot);
  const key = document.createElement("button");
  key.type = "button";
  key.className = "key";
  key.dataset.slot = String(slot);

  if (!button) {
    key.classList.add("is-empty");
    const icon = document.createElement("span");
    icon.className = "key-icon";
    icon.innerHTML = '<svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg>';
    const title = document.createElement("span");
    title.className = "key-title";
    title.textContent = "Empty";
    key.append(icon, title);
    key.title = "Drop a shortcut here";
  } else {
    const [top, bottom] = KEY_COLOURS[slot % KEY_COLOURS.length];
    key.style.setProperty("--key-top", top);
    key.style.setProperty("--key-bottom", bottom);

    const icon = document.createElement("span");
    icon.className = "key-icon";
    if (button.icon) {
      icon.innerHTML = `<img src="${iconUrl(button.icon)}" alt="" />`;
    } else if (BUILTIN_ICONS[button.action.type]) {
      icon.innerHTML = `<svg viewBox="0 0 24 24">${BUILTIN_ICONS[button.action.type]}</svg>`;
    } else {
      icon.innerHTML = `<span class="monogram">${escapeHtml(monogram(button.title))}</span>`;
    }
    const title = document.createElement("span");
    title.className = "key-title";
    title.textContent = button.title;
    key.append(icon, title);
    key.title = describe(button.action);
  }

  key.addEventListener("click", () => onKeyPressed(slot, key));
  socket.append(key);
  return socket;
}

function describe(action) {
  switch (action.type) {
    case "launch":
      return `Launch ${action.target}`;
    case "url":
      return `Open ${action.url}`;
    case "macro":
      return `Run macro "${action.name}"`;
    default:
      return action.type.replace("_", " ");
  }
}

function escapeHtml(text) {
  return text.replace(/[&<>"']/g, (character) => `&#${character.charCodeAt(0)};`);
}

// Icons are stored as files; Tauri serves them through its asset protocol.
function iconUrl(path) {
  return convertFileSrc(path);
}

function renderBody() {
  if (currentTab === "config") {
    body.replaceChildren(renderEditor());
    return;
  }
  const keys = document.createElement("div");
  keys.className = "keys";
  keys.append(...Array.from({ length: SLOTS_PER_TAB }, (_, slot) => keyElement(slot)));
  body.replaceChildren(keys, renderTray());
}

function renderTray() {
  const tray = document.createElement("div");
  tray.className = "tray";
  if (currentTab !== "home") {
    const hint = document.createElement("p");
    hint.className = "tray-hint";
    hint.textContent =
      currentTab === "macros"
        ? "Macros are coming in a later build."
        : "Drag a shortcut from the desktop onto an empty key to program it.";
    tray.append(hint);
    return tray;
  }

  tray.append(
    knobUnit("Volume", state.audio.steps, true),
    knobUnit("Mix", 5, false),
    knobUnit("SFX", 5, false),
  );
  return tray;
}

function knobUnit(label, steps, interactive) {
  const unit = document.createElement("div");
  unit.className = "knob-unit";

  const ring = document.createElement("div");
  ring.className = `knob-ring${interactive ? "" : " mini"}`;
  const knob = document.createElement("div");
  knob.className = "knob";
  knob.style.setProperty("--angle", `${-135 + (steps / VOLUME_STEPS) * 270}deg`);
  if (interactive) {
    knob.title = "Drag up or down to set the volume";
    makeRotary(knob);
  }
  ring.append(knob);

  const caption = document.createElement("span");
  caption.className = "knob-label";
  caption.textContent = label;
  unit.append(ring, caption);
  return unit;
}

// A mouse cannot turn a knob, so dragging vertically over it stands in for turning.
function makeRotary(knob) {
  let startY = null;
  let startSteps = 0;
  knob.addEventListener("pointerdown", (event) => {
    startY = event.clientY;
    startSteps = state.audio.steps;
    knob.setPointerCapture(event.pointerId);
  });
  knob.addEventListener("pointermove", (event) => {
    if (startY === null) return;
    // Every 26 pixels of upward movement raises the volume by one step.
    const delta = Math.round((startY - event.clientY) / 26);
    setVolume(startSteps + delta);
  });
  knob.addEventListener("pointerup", () => (startY = null));
  knob.addEventListener("pointercancel", () => (startY = null));
}

// ---------- Actions ----------

async function setVolume(steps) {
  const clamped = Math.max(0, Math.min(VOLUME_STEPS, steps));
  if (clamped === state.audio.steps) return;
  try {
    await invoke("set_volume", { steps: clamped });
    state.audio.steps = clamped;
    renderScreen();
    renderBody();
  } catch (error) {
    show(String(error), true);
  }
}

async function onKeyPressed(slot, key) {
  if (currentTab === "config") return;
  key.classList.add("is-pressed");
  setTimeout(() => key.classList.remove("is-pressed"), 160);
  await run("press_button", { tab: currentTab, slot });
}

function keyAtPoint(x, y) {
  return document.elementsFromPoint(x, y).find((element) => element.classList?.contains("key"));
}

function clearDropTargets() {
  document.querySelectorAll(".key.is-drop-target").forEach((key) => key.classList.remove("is-drop-target"));
}

function listenToDrops() {
  const scale = () => window.devicePixelRatio || 1;
  listen("tauri://drag-over", (event) => {
    clearDropTargets();
    if (currentTab === "config") return;
    const { x, y } = event.payload.position;
    keyAtPoint(x / scale(), y / scale())?.classList.add("is-drop-target");
  });
  listen("tauri://drag-leave", clearDropTargets);
  listen("tauri://drag-drop", async (event) => {
    clearDropTargets();
    if (currentTab === "config") return;
    const { x, y } = event.payload.position;
    const key = keyAtPoint(x / scale(), y / scale());
    if (!key) return;
    await run("assign_drop", { tab: currentTab, slot: Number(key.dataset.slot), paths: event.payload.paths });
  });
}

// ---------- Config panel ----------

const ACTION_TYPES = [
  ["launch", "Launch an application"],
  ["url", "Open a web address"],
  ["volume_up", "Volume up"],
  ["volume_down", "Volume down"],
  ["mute", "Mute or unmute"],
];

function field(labelText, control) {
  const wrapper = document.createElement("div");
  wrapper.className = "field";
  const label = document.createElement("label");
  label.textContent = labelText;
  control.id = `field-${labelText.toLowerCase().replace(/\s+/g, "-")}`;
  label.htmlFor = control.id;
  wrapper.append(label, control);
  return wrapper;
}

function select(options, value) {
  const control = document.createElement("select");
  control.className = "control";
  for (const [optionValue, text] of options) {
    const option = document.createElement("option");
    option.value = optionValue;
    option.textContent = text;
    control.append(option);
  }
  control.value = value;
  return control;
}

function renderEditor() {
  const editor = document.createElement("div");
  editor.className = "editor";
  editor.append(renderKeyEditor(), renderOutputEditor());
  return editor;
}

function renderKeyEditor() {
  const panel = document.createElement("section");
  panel.className = "panel";
  const title = document.createElement("h2");
  title.className = "panel-title";
  title.textContent = "Key setup";
  panel.append(title);

  const tabSelect = select(
    state.tabs.filter((tab) => tab.id !== "config").map((tab) => [tab.id, tab.label]),
    editing.tab,
  );
  const targetInput = Object.assign(document.createElement("input"), { className: "control", type: "text", spellcheck: false });
  const typeSelect = select(ACTION_TYPES, "launch");
  const titleInput = Object.assign(document.createElement("input"), { className: "control", type: "text", spellcheck: false });
  const picker = document.createElement("div");
  picker.className = "slot-picker";

  function fillForm() {
    const button = buttonAt(editing.tab, editing.slot);
    titleInput.value = button?.title ?? "";
    typeSelect.value = button?.action.type ?? "launch";
    targetInput.value =
      button?.action.type === "launch" || button?.action.type === "url"
        ? button.action.type === "url"
          ? button.action.url
          : button.action.target
        : "";
    targetInput.disabled = !needsTarget(typeSelect.value);
    targetInput.placeholder = typeSelect.value === "url" ? "https://example.com" : "C:\\Path\\To\\App.exe";
    picker.replaceChildren(
      ...Array.from({ length: SLOTS_PER_TAB }, (_, slot) => {
        const choice = document.createElement("button");
        choice.type = "button";
        choice.className = `slot${buttonAt(editing.tab, slot) ? " is-set" : ""}${slot === editing.slot ? " is-active" : ""}`;
        choice.textContent = String(slot + 1);
        choice.addEventListener("click", () => {
          editing.slot = slot;
          fillForm();
        });
        return choice;
      }),
    );
  }

  tabSelect.addEventListener("change", () => {
    editing.tab = tabSelect.value;
    fillForm();
  });
  typeSelect.addEventListener("change", () => fillForm());
  fillForm();

  const save = document.createElement("button");
  save.type = "button";
  save.className = "btn btn-primary";
  save.textContent = "Save key";
  save.addEventListener("click", async () => {
    const type = typeSelect.value;
    const action = { type };
    if (type === "launch") action.target = targetInput.value.trim();
    if (type === "url") action.url = targetInput.value.trim();
    const title = titleInput.value.trim() || (type === "launch" ? targetInput.value.split(/[\\/]/).pop() : type.replace("_", " "));
    await run(
      "set_button",
      { button: { tab: editing.tab, slot: editing.slot, title, icon: buttonAt(editing.tab, editing.slot)?.icon ?? null, action } },
      `Saved "${title}"`,
    );
    fillForm();
  });

  const clear = document.createElement("button");
  clear.type = "button";
  clear.className = "btn";
  clear.textContent = "Clear key";
  clear.addEventListener("click", async () => {
    await run("clear_button", { tab: editing.tab, slot: editing.slot }, "Key cleared");
    fillForm();
  });

  const actions = document.createElement("div");
  actions.className = "actions";
  actions.append(save, clear);
  const row = document.createElement("div");
  row.className = "row";
  row.append(field("Panel", tabSelect), field("Action", typeSelect));
  panel.append(row, field("Title", titleInput), field("Application or address", targetInput), field("Key", picker), actions);
  return panel;
}

function needsTarget(type) {
  return type === "launch" || type === "url";
}

function renderOutputEditor() {
  const panel = document.createElement("section");
  panel.className = "panel";
  const title = document.createElement("h2");
  title.className = "panel-title";
  title.textContent = "Sound output";
  panel.append(title);

  const devices = document.createElement("div");
  devices.className = "devices";
  if (state.audio.outputs.length === 0) {
    const note = document.createElement("p");
    note.className = "empty-note";
    note.textContent = "No audio output was found on this computer.";
    devices.append(note);
  }
  for (const device of state.audio.outputs) {
    const choice = document.createElement("div");
    choice.className = `device${device.is_default ? " is-default" : ""}`;
    choice.textContent = device.name;
    if (device.is_default) {
      const tag = document.createElement("span");
      tag.className = "device-tag";
      tag.textContent = "Default";
      choice.append(tag);
    } else {
      choice.addEventListener("click", async () => {
        await run("set_output", { id: device.id }, `Sound now plays through "${device.name}"`);
      });
    }
    devices.append(choice);
  }

  const folder = document.createElement("button");
  folder.type = "button";
  folder.className = "btn";
  folder.style.marginTop = "10px";
  folder.textContent = "Open settings folder";
  folder.addEventListener("click", () => run("open_config_folder"));
  panel.append(devices, folder);
  return panel;
}

// ---------- Start ----------

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") invoke("hide_panel");
});

listen("pad://audio-changed", (event) => {
  state.audio = event.payload;
  renderScreen();
  if (currentTab === "home") renderBody();
});

async function start() {
  const loaded = await invoke("get_state");
  Object.assign(state, loaded);
  listenToDrops();
  render();
}

start().catch((error) => show(String(error), true));
