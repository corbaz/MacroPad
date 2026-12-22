// MacroPad panel UI. Presentation only: every action is delegated to a Tauri
// command and this file just renders the state those commands return.

// Outside the app (for example when previewing the panel in a browser) a small
// stand-in provides sample data so the design can be checked without Rust.
const { invoke, listen } =
  window.__TAURI__?.core && window.__TAURI__.event
    ? { ...window.__TAURI__.core, ...window.__TAURI__.event }
    : createPreviewBridge();

function createPreviewBridge() {
  const preview = {
    version: "preview",
    tabs: [
      ["home", "Home", 10],
      ["favorites", "Favorites", 25],
      ["internet", "Internet", 25],
      ["system", "System", 25],
      ["macros", "Macros", 25],
      ...[1, 2, 3, 4, 5, 6].map((n) => [`custom${n}`, "", 25]),
      ["config", "Config", 25],
    ].map(([id, label, slots]) => ({ id, label, default_label: label, custom: id.startsWith("custom"), slots })),
    theme: "dark",
    enhancer: {
      settings: { enabled: false, output: "", boost: 3, preset: "party", balance: 0 },
      available: true,
      presets: ["flat", "classical", "club", "dance", "fullbass", "fullbasstreble", "fulltreble", "headphones", "largehall", "live", "party", "pop", "reggae", "rock", "ska", "soft", "softrock", "techno"],
      boosts: [1, 1.5, 2, 3, 5],
    },
    icons: {},
    backgrounds: {},
    favorites: [{ tab: "internet", slot: 1 }],
    protected: ["home/0", "home/1", "home/2"],
    closable: ["internet/0", "internet/1"],
    buttons: [
      { tab: "home", slot: 0, title: "Volume -", icon: null, action: { type: "volume_down" } },
      { tab: "home", slot: 1, title: "Volume +", icon: null, action: { type: "volume_up" } },
      { tab: "home", slot: 2, title: "Mute", icon: null, action: { type: "mute" } },
      { tab: "internet", slot: 0, title: "Chrome", icon: null, action: { type: "launch", target: "chrome.exe" } },
      { tab: "internet", slot: 1, title: "Firefox", icon: null, favorite: true, action: { type: "launch", target: "firefox.exe" } },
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
      inputs: [
        { id: "10", name: "Microphone (Headset)", is_default: true },
        { id: "11", name: "Webcam microphone", is_default: false },
      ],
    },
  };
  window.previewEvents = {
    handlers: {},
    emit: (name, payload) => (window.previewEvents.handlers[name] ?? []).forEach((handler) => handler({ payload })),
  };
  return {
    invoke: async (command, args) => {
      // The preview has no core; logging each call shows what the panel would ask for.
      console.info("preview invoke", command, JSON.stringify(args ?? {}));
      if (command === "set_theme") preview.theme = args.theme;
      if (command === "move_button") return preview;
      if (command === "set_flags" || command === "clear_buttons") return command === "clear_buttons" ? { state: preview, cleared: args.keys.length } : preview;
      if (command === "set_enhancer") {
        preview.enhancer.settings = args.settings;
        return preview;
      }
      if (command === "set_balance" || command === "set_mic_volume") return null;
      if (command === "close_app") return `Closed "${preview.buttons.find((b) => b.tab === args.tab && b.slot === args.slot)?.title}"`;
      if (command === "transfer_button") {
        const key = preview.buttons.find((b) => b.tab === args.tab && b.slot === args.slot);
        const used = new Set(preview.buttons.filter((b) => b.tab === args.to).map((b) => b.slot));
        const slot = [...Array(25).keys()].find((index) => !used.has(index));
        if (args.keep) preview.buttons.push({ ...key, tab: args.to, slot });
        else Object.assign(key, { tab: args.to, slot });
        return { state: preview, slot };
      }
      if (command === "rename_tab") {
        const tab = preview.tabs.find((item) => item.id === args.tab);
        tab.label = args.name || tab.default_label;
        return preview;
      }
      if (command === "set_button") {
        preview.buttons = preview.buttons.filter((b) => !(b.tab === args.button.tab && b.slot === args.button.slot));
        preview.buttons.push({ ...args.button, title: args.button.title || "Key" });
        return preview;
      }
      if (command === "clear_button") {
        preview.buttons = preview.buttons.filter((b) => !(b.tab === args.tab && b.slot === args.slot));
        return preview;
      }
      if (command === "assign_url") {
        preview.buttons.push({ tab: args.tab, slot: args.slot, title: new URL(args.url).hostname, action: { type: "url", url: args.url } });
        return preview;
      }
      if (command === "test_output" || command === "test_input") await new Promise((done) => setTimeout(done, 800));
      return command === "get_state" || command === "set_theme" ? preview : undefined;
    },
    // Events can be sent by hand from the developer tools: `previewEvents.emit(name, payload)`.
    listen: (name, handler) => {
      (previewEvents.handlers[name] ||= []).push(handler);
      return () => {};
    },
  };
}

const VOLUME_STEPS = 10;
// Number of keys a tab holds, as the core reports it.
function slotsOf(tabId) {
  return state.tabs.find((tab) => tab.id === tabId)?.slots ?? 0;
}
const HINTS = {
  home: "Click a key to run it. Drag the knob to set the volume; double-click it to mute.",
  internet: "Click a key to run it. Drop a shortcut on the panel; drag a key to reorder.",
  system: "Click a key to run it. Drop a shortcut on the panel; drag a key to reorder.",
  macros: "Macros run a sequence of actions. They are configured from the Config panel.",
  favorites: "Your starred keys from every panel. Click the star on any key to add it here.",
  config: "Choose a panel and a key, then pick what it does and save.",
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
  icons: {},
  backgrounds: {},
  favorites: [],
  protected: [],
  closable: [],
  theme: "dark",
  audio: { steps: 0, muted: false, outputs: [], inputs: [] },
};
let currentTab = "home";
// The key being edited, and the panel shown in the picker: a real panel or
// "favorites", which lists starred keys of every panel.
const editing = { tab: "internet", slot: 0, view: "internet" };

const body = document.getElementById("body");
const tabs = document.getElementById("tabs");
const toast = document.getElementById("toast");
let toastTimer = null;

function buttonAt(tab, slot) {
  return state.buttons.find((button) => button.tab === tab && button.slot === slot);
}

// A note at the bottom; a problem shows as a warning in the middle of the
// panel, stays longer and goes away with a click.
function show(message, isError = false) {
  toast.textContent = message;
  toast.classList.toggle("is-error", isError);
  toast.classList.add("is-visible");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toast.classList.remove("is-visible"), isError ? 6000 : 2800);
}
toast.addEventListener("click", () => toast.classList.remove("is-visible"));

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
  renderSync();
  document.getElementById("footer-hint").textContent = HINTS[currentTab] ?? HINTS.internet;
}

// The volume slider beside the enhancer boost: it drives whichever output is
// in use.
function renderQuickVolume() {
  const { steps, muted } = state.audio;
  const slider = document.getElementById("quick-volume-slider");
  if (document.activeElement !== slider || !slider.matches(":active")) slider.value = String(steps);
  slider.style.setProperty("--fill", `${(steps / VOLUME_STEPS) * 100}%`);
  document.getElementById("quick-volume-value").textContent = muted ? "0" : String(steps);
  document.getElementById("quick-volume").classList.toggle("is-muted", muted);
  document.getElementById("quick-volume-speaker").title = muted ? "Unmute" : "Mute";
}

function renderScreen() {
  renderQuickVolume();
  const { steps, muted, outputs } = state.audio;
  const meter = document.getElementById("meter");
  meter.replaceChildren(
    ...Array.from({ length: VOLUME_STEPS }, (_, index) => {
      const segment = document.createElement("span");
      segment.className = `seg${index < steps ? " on" : ""}`;
      // Each segment is one step: clicking it sets the volume there. Clicking the
      // top lit segment again turns it off, so the volume can reach zero.
      const level = index + 1;
      segment.title = `Volume ${level}`;
      segment.addEventListener("click", () => setVolume(level === steps && !muted ? index : level));
      return segment;
    }),
  );
  document.getElementById("volume-label").textContent = muted
    ? "Muted"
    : `Volume ${steps}/${VOLUME_STEPS}`;
  document.getElementById("mute-label").textContent = muted ? "Sound off" : "Sound on";
  document.getElementById("output-name").textContent =
    (state.enhancer?.settings.enabled
      ? outputs.find((device) => device.id === state.enhancer.settings.output)
      : outputs.find((device) => device.is_default)
    )?.name ?? "No output";
  const speaker = document.getElementById("speaker");
  speaker.classList.toggle("is-muted", muted);
  speaker.title = muted ? "Unmute" : "Mute";
  const screen = document.getElementById("screen");
  screen.classList.toggle("is-muted", muted);
  // The display belongs to the audio panel, so only Home shows it.
  screen.hidden = currentTab !== "home";
  // Home shows its keys right under the tabs, and the display below them.
  document.getElementById("deck").classList.toggle("is-home", currentTab === "home");
  screen.classList.toggle("show-routing", currentTab === "home");
  // While the enhancer runs, the system plays into the cable; the list shows
  // the real device the enhanced sound goes to instead.
  // The virtual cable never shows, on or off, so the list keeps its size.
  const enhancer = state.enhancer?.settings;
  const real = state.audio.outputs.filter((device) => !isCable(device));
  const listed = enhancer?.enabled
    ? real.map((device) => ({ ...device, is_default: device.id === enhancer.output }))
    : real;
  renderRouting("routing-outputs", "output", listed, "set_output", "No audio output found");
  renderEnhancer();
  renderRouting("routing-inputs", "input", state.audio.inputs ?? [], "set_input", "No microphone found");
}

// The test button beside each device tries it without making it the default:
// an output plays a chime, a microphone records a few seconds and plays them back.
const testing = new Set();

function testButton(group, device) {
  const isOutput = group === "output";
  const button = document.createElement("button");
  button.type = "button";
  button.className = `routing-test${testing.has(device.id) ? " is-busy" : ""}`;
  button.title = isOutput ? `Play a test sound on ${device.name}` : `Record 3 seconds from ${device.name} and play them back`;
  button.setAttribute("aria-label", button.title);
  button.innerHTML = isOutput
    ? '<svg viewBox="0 0 24 24"><path d="M8 5.5v13l10-6.5z"/></svg>'
    : '<svg viewBox="0 0 24 24"><rect x="9" y="3" width="6" height="11" rx="3"/><path d="M6 11a6 6 0 0 0 12 0M12 17v4"/></svg>';
  button.addEventListener("click", async () => {
    if (testing.has(device.id)) return;
    testing.add(device.id);
    renderScreen();
    show(isOutput ? `Playing a test sound on "${device.name}"` : `Recording from "${device.name}": speak now…`);
    try {
      await invoke(isOutput ? "test_output" : "test_input", { id: device.id, name: device.name });
      if (!isOutput) show("Done. That was your microphone.");
    } catch (error) {
      show(String(error), true);
    } finally {
      testing.delete(device.id);
      renderScreen();
    }
  });
  return button;
}

// One radio button per device; choosing one makes it the system default.
// The virtual cable: VB-Cable on Windows, BlackHole on macOS.
const isCable = (device) => device.name.startsWith("CABLE In") || device.name.startsWith("BlackHole");

// The ten-band curves of Winamp and VLC, with their Spanish names.
const PRESET_LABELS = {
  flat: "Plano",
  classical: "Clásica",
  club: "Club",
  dance: "Dance",
  fullbass: "Graves+",
  fullbasstreble: "Graves y agudos",
  fulltreble: "Agudos+",
  headphones: "Auriculares",
  largehall: "Sala grande",
  live: "En vivo",
  party: "Fiesta",
  pop: "Pop",
  reggae: "Reggae",
  rock: "Rock",
  ska: "Ska",
  soft: "Suave",
  softrock: "Rock suave",
  techno: "Techno",
};

// Enhancer: on/off, volume boost up to 500 % and an equaliser preset. Every
// change is applied and saved at once.
function renderEnhancer() {
  const panel = document.getElementById("enhancer");
  const info = state.enhancer;
  // The volume slider lives in this row too and is never rebuilt, so a drag
  // on it survives the redraws its own volume changes cause.
  const slider = document.getElementById("quick-volume");
  for (const child of [...panel.children]) if (child !== slider) child.remove();
  if (!info) return;
  const settings = info.settings;
  const apply = (change) => run("set_enhancer", { settings: { ...settings, ...change } });

  const power = document.createElement("button");
  power.type = "button";
  power.className = `enhancer-power${settings.enabled ? " is-on" : ""}`;
  power.textContent = "Ecualizador";
  power.disabled = !info.available;
  power.title = info.available
    ? "Procesa todo el sonido del sistema: amplificación, ecualizador y balance. Agrega unos milisegundos de demora."
    : "Necesita instalado un cable de audio virtual gratuito: VB-Cable en Windows, BlackHole 2ch en Mac";
  // Turning it on keeps the sound on the output chosen in the list.
  power.addEventListener("click", () => {
    if (settings.enabled) return apply({ enabled: false });
    const chosen = state.audio.outputs.find((device) => device.is_default && !isCable(device));
    apply({ enabled: true, ...(chosen ? { output: chosen.id, output_name: chosen.name } : {}) });
  });

  const boost = segmented(
    info.boosts.map((value) => [String(value), `${Math.round(value * 100)}%`]),
    String(settings.boost),
  );
  boost.classList.add("enhancer-boost");
  boost.title = "Amplificación del volumen; un limitador evita que distorsione";
  boost.addEventListener("change", () => apply({ boost: Number(boost.value) }));

  // One button per curve, so a single press changes it.
  const preset = segmented(
    info.presets.map((name) => [name, PRESET_LABELS[name] ?? name]),
    settings.preset,
  );
  preset.classList.add("enhancer-preset");
  preset.title = "Curva de ecualización de 10 bandas (las de Winamp y VLC)";
  preset.addEventListener("change", () => apply({ preset: preset.value }));

  // First line: switch, boost and volume; second line: the presets. Dimmed while off.
  for (const group of [boost, preset]) group.classList.toggle("is-off", !settings.enabled);
  panel.insertBefore(power, slider);
  panel.insertBefore(boost, slider);
  panel.append(preset);
}

function renderRouting(listId, group, devices, command, emptyText) {
  const list = document.getElementById(listId);
  if (devices.length === 0) {
    const note = document.createElement("span");
    note.className = "routing-empty";
    note.textContent = emptyText;
    list.replaceChildren(note);
    return;
  }
  list.replaceChildren(
    ...devices.map((device) => {
      const option = document.createElement("label");
      option.className = `routing-option${device.is_default ? " is-current" : ""}`;
      option.title = device.name;
      const radio = Object.assign(document.createElement("input"), {
        type: "radio",
        name: group,
        value: device.id,
        checked: device.is_default,
      });
      radio.addEventListener("change", async () => {
        try {
          await invoke(command, { id: device.id });
          for (const other of devices) other.is_default = other.id === device.id;
          // With the enhancer on, the chosen output is where its sound goes.
          const enhancer = state.enhancer?.settings;
          if (group === "output" && enhancer?.enabled) Object.assign(enhancer, { output: device.id, output_name: device.name });
          renderScreen();
        } catch (error) {
          show(String(error), true);
          renderScreen();
        }
      });
      const name = document.createElement("span");
      name.textContent = device.name;
      option.append(radio, name);
      const row = document.createElement("div");
      row.className = "routing-row";
      row.append(option, testButton(group, device));
      return row;
    }),
  );
}

// The built-in tabs on the first row, the six owner-named ones on the second.
function renderTabs() {
  const row = (list) => {
    const line = document.createElement("div");
    line.className = "tab-row";
    line.append(
      ...list.map((tab) => {
        const button = document.createElement("button");
        button.type = "button";
        button.className = `tab${tab.id === currentTab ? " is-active" : ""}${tab.label ? "" : " is-unnamed"}`;
        button.innerHTML = tabMarkup(tab);
        button.dataset.tab = tab.id;
        if (!tab.label) button.title = "Name this tab in Config";
        button.addEventListener("click", () => {
          currentTab = tab.id;
          render();
        });
        return button;
      }),
    );
    return line;
  };
  // Two rows of six, in order: the first custom panel closes the top row and
  // Config, the last tab of all, closes the bottom one.
  tabs.replaceChildren(row(state.tabs.slice(0, 6)), row(state.tabs.slice(6)));
}

// A tab's name; an unnamed custom tab shows its number instead ("Panel 7"
// for custom1), as it always has.
function tabName(tab) {
  return tab.label || (tab.custom ? `Panel ${6 + Number(tab.id.replace("custom", ""))}` : tab.default_label);
}

// A tab's name as shown on a tab button: Favorites carries a yellow star.
function tabMarkup(tab) {
  const star = tab.id === "favorites" ? `<svg class="tab-star" viewBox="0 0 24 24" aria-hidden="true">${TOOL_ICONS.favorite}</svg>` : "";
  return `${star}${escapeHtml(tabName(tab))}`;
}

/// The icon of a key: its stored picture, a built-in symbol or its initials.
function iconMarkup(tab, slot, button) {
  const stored = state.icons[`${tab}/${slot}`];
  if (stored) return `<img src="${stored}" alt="" />`;
  if (BUILTIN_ICONS[button.action.type]) return `<svg viewBox="0 0 24 24">${BUILTIN_ICONS[button.action.type]}</svg>`;
  return `<span class="monogram">${escapeHtml(monogram(button.title))}</span>`;
}

const TOOL_ICONS = {
  copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V5a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v10a1 1 0 0 0 1 1h3"/>',
  mic: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M6 11a6 6 0 0 0 12 0M12 17v4"/>',
  video: '<rect x="3" y="6" width="13" height="12" rx="2"/><path d="M16 10l5-3v10l-5-3"/>',
  snip: '<path d="M4 8V4h4M16 4h4v4M20 16v4h-4M8 20H4v-4"/><circle cx="12" cy="12" r="2.5"/>',
  stop: '<rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor"/>',
  favorite: '<path d="M12 3.5l2.6 5.3 5.9.9-4.3 4.1 1 5.8-5.2-2.7-5.2 2.7 1-5.8-4.3-4.1 5.9-.9z"/>',
  locked: '<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>',
  unlocked: '<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 7.5-2"/>',
  edit: '<path d="M4 20h4L19 9l-4-4L4 16v4z"/><path d="M13.5 6.5l4 4"/>',
  clear: '<path d="M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13"/>',
  close: '<path d="M12 3v8"/><path d="M6.3 6.8a8 8 0 1 0 11.4 0"/>',
};

// Closes the program a key opens, on whichever computer runs it.
async function closeApp(tab, slot) {
  const note = await run("close_app", { tab, slot });
  if (typeof note === "string") show(note);
}

/// The star in the bottom left corner of a used key; padlock, copy, pencil,
/// trash and power button in the top right one, small enough to stay inside the key. An active
/// star or closed padlock stays visible; the rest appear on hover.
function keyTools(ref, button) {
  const star = document.createElement("div");
  star.className = "key-tools key-tools-star";
  const tools = document.createElement("div");
  tools.className = "key-tools key-tools-corner";
  const tool = (name, icon, label, active, action) => {
    const control = document.createElement("span");
    control.className = `key-tool key-tool-${name}${active ? " is-on" : ""}`;
    control.setAttribute("role", "button");
    control.title = label;
    control.innerHTML = `<svg viewBox="0 0 24 24">${TOOL_ICONS[icon]}</svg>`;
    // The tool must not press or drag the key underneath.
    control.addEventListener("pointerdown", (event) => event.stopPropagation());
    control.addEventListener("click", (event) => {
      event.stopPropagation();
      action();
    });
    return control;
  };
  // Flags that are off are left out of the stored key, so they arrive undefined.
  const favorite = Boolean(button.favorite);
  const locked = Boolean(button.locked);
  const flags = (nextFavorite, nextLocked, message) =>
    run("set_flags", { tab: ref.tab, slot: ref.slot, favorite: nextFavorite, locked: nextLocked }, message);
  star.append(
    tool("favorite", "favorite", favorite ? "Remove from Favorites" : "Add to Favorites", favorite, () =>
      flags(!favorite, locked, favorite ? "Removed from Favorites" : "Added to Favorites"),
    ),
  );
  tools.append(
    tool("lock", locked ? "locked" : "unlocked", locked ? "Unlock: allow clearing" : "Lock: prevent clearing", locked, () =>
      flags(favorite, !locked, locked ? "Unlocked" : "Locked"),
    ),
    ...(reference(button.action)
      ? [
          tool("copy", "copy", `Copy ${reference(button.action)}`, false, () =>
            run("copy_text", { text: reference(button.action) }, "Path copied"),
          ),
        ]
      : []),
    tool("edit", "edit", "Edit this key", false, () => {
      editing.tab = ref.tab;
      editing.slot = ref.slot;
      editing.view = currentTab === "favorites" ? "favorites" : ref.tab;
      currentTab = "config";
      render();
    }),
  );
  if (!isProtected(ref.tab, ref.slot)) {
    tools.append(
      tool("clear", "clear", "Clear this key", false, () => run("clear_button", { tab: ref.tab, slot: ref.slot }, `Cleared "${button.title}"`)),
    );
  }
  // The power button closes the row, right of the trash.
  if (state.closable.includes(`${ref.tab}/${ref.slot}`)) {
    tools.append(tool("close", "close", `Close ${button.title} if it is open`, false, () => closeApp(ref.tab, ref.slot)));
  }
  const corners = document.createDocumentFragment();
  corners.append(star, tools);
  return corners;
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

/// The key shown at a position of the current tab. On Favorites it is a key of
/// another panel; everywhere else it is the tab's own key.
function keyRef(position) {
  if (currentTab === "favorites") return state.favorites[position] ?? null;
  return { tab: currentTab, slot: position };
}

function isProtected(tab, slot) {
  return state.protected.includes(`${tab}/${slot}`);
}

function keyElement(position) {
  const socket = document.createElement("div");
  socket.className = "socket";
  socket.dataset.slot = String(position);
  const ref = keyRef(position);
  const slot = ref?.slot ?? position;

  const button = ref ? buttonAt(ref.tab, ref.slot) : null;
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
    title.textContent = currentTab === "favorites" ? "" : "Empty";
    key.append(icon, title);
    key.title = currentTab === "favorites" ? "Mark a key with its star to show it here" : "Drop a shortcut here";
  } else {
    const [top, bottom] = KEY_COLOURS[slot % KEY_COLOURS.length];
    key.style.setProperty("--key-top", top);
    key.style.setProperty("--key-bottom", bottom);

    const icon = document.createElement("span");
    icon.className = "key-icon";
    icon.innerHTML = iconMarkup(ref.tab, slot, button);
    const title = document.createElement("span");
    title.className = "key-title";
    title.textContent = button.title;
    const picture = state.backgrounds?.[`${ref.tab}/${slot}`];
    if (picture) {
      // A video thumbnail or image covers the key; the title stays readable on a shade.
      key.classList.add("has-picture");
      key.style.backgroundImage = `url("${picture}")`;
      // Social links keep the site's icon in the middle of their preview.
      if (button.icon) {
        const badge = document.createElement("span");
        badge.className = "key-badge";
        badge.innerHTML = iconMarkup(ref.tab, slot, button);
        key.append(badge);
      }
      key.append(title);
    } else {
      key.append(icon, title);
    }
    // The full title, which a long one shows cut on the key, then what it does.
    key.title = `${button.title}\n${describe(button.action)}`;
  }

  key.addEventListener("click", () => {
    // A click that ends a drag must not also run the key.
    if (key.dataset.dragged) {
      delete key.dataset.dragged;
      return;
    }
    if (button) onKeyPressed(ref, key);
  });
  if (button && currentTab !== "favorites") makeDraggable(key, currentTab, slot, true);
  socket.append(key);
  if (button) socket.append(keyTools(ref, button));
  else if (ref && currentTab !== "favorites" && currentTab !== "config") socket.append(recordTool(ref, key));
  return socket;
}

// The key being recorded into, and what is recorded: "audio" or "video".
let recording = null;

const CAPTURES = {
  audio: { icon: "mic", label: "Record sound: your voice and what is playing", start: "start_recording", busy: "Recording sound… press stop to finish", name: "Recording" },
  video: { icon: "video", label: "Record a video of the screen, with the sound and your voice", start: "start_screen_recording", busy: "Recording the screen… press stop to finish", name: "Screen video" },
};

// An empty key offers captures: sound from the microphone (MP3), a video of
// the screen (MP4) and a picture of a part of the screen (PNG). Each asks for
// a name when it ends; the key then opens the file.
function recordTool(ref, key) {
  const active = recording?.tab === ref.tab && recording?.slot === ref.slot;
  if (active) key.classList.add("is-recording");
  const tools = document.createElement("div");
  tools.className = "key-tools";
  const tool = (icon, label, on, action) => {
    const control = document.createElement("span");
    control.className = `key-tool key-tool-record${on ? " is-on" : ""}`;
    control.setAttribute("role", "button");
    control.title = label;
    control.innerHTML = `<svg viewBox="0 0 24 24">${TOOL_ICONS[icon]}</svg>`;
    control.addEventListener("pointerdown", (event) => event.stopPropagation());
    control.addEventListener("click", (event) => {
      event.stopPropagation();
      action();
    });
    return control;
  };
  if (active) {
    tools.append(
      tool("stop", "Stop recording", true, async () => {
        const kind = recording.kind;
        recording = null;
        render();
        show("Finishing…");
        try {
          await invoke("stop_recording");
          await nameCapture(ref, CAPTURES[kind].name);
        } catch (error) {
          show(String(error), true);
        }
      }),
    );
    return tools;
  }
  const start = async (kind) => {
    if (recording) return show("Stop the current recording first", true);
    try {
      let args = {};
      if (kind === "video") {
        const choice = await chooseScreen();
        if (choice === undefined) return;
        args = { screen: choice };
      }
      await invoke(CAPTURES[kind].start, args);
      recording = { tab: ref.tab, slot: ref.slot, kind };
      show(CAPTURES[kind].busy);
      render();
    } catch (error) {
      show(String(error), true);
    }
  };
  tools.append(
    tool("mic", CAPTURES.audio.label, false, () => start("audio")),
    tool("video", CAPTURES.video.label, false, () => start("video")),
    tool("snip", "Take a picture of a part of the screen", false, async () => {
      if (recording) return show("Stop the current recording first", true);
      try {
        if (await invoke("capture_region")) await nameCapture(ref, "Screenshot");
        else show("Screenshot cancelled");
      } catch (error) {
        show(String(error), true);
      }
    }),
  );
  return tools;
}

// With more than one screen, asks which to record: every screen (the default)
// or one of them. Resolves to null for every screen, an index for one, or
// undefined when cancelled.
async function chooseScreen() {
  const screens = await invoke("list_screens").catch(() => []);
  if (screens.length < 2) return null;
  return new Promise((resolve) => {
    const overlay = document.createElement("div");
    overlay.className = "name-dialog";
    const box = document.createElement("div");
    box.className = "name-box";
    const heading = document.createElement("label");
    heading.textContent = "Record which screen?";
    box.append(heading);
    const finish = (value) => {
      overlay.remove();
      resolve(value);
    };
    const choice = (text, value) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = value === null ? "btn btn-primary" : "btn";
      button.textContent = text;
      button.addEventListener("click", () => finish(value));
      return button;
    };
    box.append(choice("All screens", null));
    screens.forEach((screen, index) => {
      const name = screen.name || `${screen.area.width}×${screen.area.height}`;
      box.append(choice(`Screen ${index + 1}: ${name}${screen.primary ? " (main)" : ""}`, index));
    });
    const cancel = choice("Cancel", undefined);
    cancel.className = "btn";
    box.append(cancel);
    overlay.append(box);
    document.body.append(overlay);
    box.querySelector(".btn-primary").focus();
  });
}

// Asks for the capture's name (the extension is added on its own), then saves
// it into the key. Cancelling throws the capture away.
function nameCapture(ref, suggestion) {
  return new Promise((resolve) => {
    const overlay = document.createElement("div");
    overlay.className = "name-dialog";
    overlay.innerHTML = `<form class="name-box">
        <label for="capture-name">Name</label>
        <input id="capture-name" type="text" maxlength="80" autocomplete="off" />
        <div class="name-actions">
          <button type="button" class="btn" data-discard>Discard</button>
          <button type="submit" class="btn btn-primary">Save</button>
        </div>
      </form>`;
    const input = overlay.querySelector("input");
    input.value = suggestion;
    const close = () => {
      overlay.remove();
      resolve();
    };
    overlay.querySelector("form").addEventListener("submit", async (event) => {
      event.preventDefault();
      close();
      await run("save_capture", { tab: ref.tab, slot: ref.slot, name: input.value }, "Saved");
    });
    overlay.querySelector("[data-discard]").addEventListener("click", async () => {
      close();
      await invoke("discard_capture").catch(() => {});
      show("Capture discarded");
    });
    document.body.append(overlay);
    input.focus();
    input.select();
  });
}

// The file path or address a key opens, for copying.
function reference(action) {
  if (action.type === "launch") return action.target;
  if (action.type === "url") return action.url;
  return null;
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

function renderBody() {
  if (currentTab === "config") {
    body.replaceChildren(renderEditor());
    return;
  }
  // Unsaved edits are dropped when leaving Config.
  draft.key = null;
  picking.on = false;
  const keys = document.createElement("div");
  keys.append(...Array.from({ length: slotsOf(currentTab) }, (_, slot) => keyElement(slot)));
  if (currentTab === "home") {
    keys.className = "keys";
    body.replaceChildren(keys, renderTray());
  } else {
    // The other tabs fill the whole body with a 4 x 4 grid, so every point
    // of it belongs to a key and accepts a drop.
    keys.className = "keys grid";
    body.replaceChildren(keys);
  }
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
        : currentTab === "favorites"
        ? "Star a key on any panel to keep it here."
        : "Drag a shortcut from the desktop onto an empty key to program it.";
    tray.append(hint);
    return tray;
  }

  tray.append(
    knobUnit("Volume", state.audio.steps, true),
    miniKnob({
      label: "Balance",
      value: state.enhancer?.settings.enabled ? state.enhancer.settings.balance : state.audio.balance ?? 0,
      // The scale reads 0 (left only) to 10 (right only); 5 is both sides.
      min: -5,
      max: 5,
      reset: 0,
      marks: true,
      markLabel: (value) => value + 5,
      disabled: state.audio.balance == null && !state.enhancer?.settings.enabled,
      disabledHint: "This output has no separate left and right volume. Turn the Enhancer on to balance it.",
      text: (v) => (v === 0 ? "Both" : v === -5 ? "Left only" : v === 5 ? "Right only" : v < 0 ? `Left ${-v}` : `Right ${v}`),
      hint: "0 sends the sound to the left earphone, 10 to the right, 5 to both. Double-click for both.",
      apply: (balance) =>
        state.enhancer?.settings.enabled
          ? invoke("set_enhancer", { settings: { ...state.enhancer.settings, balance } }).then((result) => {
              state.enhancer = result.enhancer;
              return result.audio;
            })
          : invoke("set_balance", { balance }),
    }),
    miniKnob({
      label: "Mic",
      value: state.audio.mic_steps ?? 0,
      min: 0,
      max: VOLUME_STEPS,
      disabled: state.audio.mic_steps == null,
      reset: MIC_DEFAULT,
      marks: true,
      disabledHint: "No microphone",
      text: (v) => `${v}/10`,
      hint: `Drag up or down to set the microphone volume. Double-click for ${MIC_DEFAULT}, a level with headroom against distortion.`,
      apply: (steps) => invoke("set_mic_volume", { steps }),
    }),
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
  if (!interactive) {
    unit.append(ring, caption);
    return unit;
  }

  // The volume knob carries a 0-10 scale around it; clicking a number jumps to it.
  const dial = document.createElement("div");
  dial.className = `knob-dial${state.audio.muted ? " is-muted" : ""}`;
  for (let value = 0; value <= VOLUME_STEPS; value += 1) {
    const mark = document.createElement("span");
    mark.className = `knob-mark${value <= steps && value > 0 ? " on" : ""}`;
    mark.textContent = value;
    const angle = ((-135 + (value / VOLUME_STEPS) * 270) * Math.PI) / 180;
    mark.style.transform = `translate(${Math.sin(angle) * 40}px, ${-Math.cos(angle) * 40}px)`;
    mark.addEventListener("click", () => setVolume(value));
    dial.append(mark);
  }
  dial.append(ring);

  const readout = document.createElement("div");
  readout.className = `knob-readout${state.audio.muted ? " is-muted" : ""}`;
  const value = document.createElement("span");
  value.className = "knob-value";
  value.textContent = steps;
  // The muted badge always takes its space, so nothing around it moves.
  const badge = document.createElement("span");
  badge.className = "knob-badge";
  badge.textContent = "Muted";
  readout.append(value, caption, badge);
  unit.classList.add("volume");
  unit.append(dial, readout);
  return unit;
}

// A small knob for one audio setting: dragging vertically turns it, the value
// is applied at once and shown under the label.
// Microphone level a double click restores: loud enough for speech while leaving
// headroom, since clipping ruins a recording and a low level only needs a nudge.
const MIC_DEFAULT = 9;

function miniKnob({ label, value, min, max, step = 1, reset, marks, markLabel = (value) => value, disabled, disabledHint, text, hint, apply }) {
  const unit = document.createElement("div");
  unit.className = `knob-unit${disabled ? " is-disabled" : ""}`;
  const ring = document.createElement("div");
  ring.className = "knob-ring mini";
  const knob = document.createElement("div");
  knob.className = "knob";
  const angle = (v) => `${-135 + ((v - min) / (max - min)) * 270}deg`;
  knob.style.setProperty("--angle", angle(value));
  knob.title = disabled ? disabledHint : hint;
  ring.append(knob);
  const caption = document.createElement("span");
  caption.className = "knob-label";
  caption.textContent = label;
  const readout = document.createElement("span");
  readout.className = "knob-mini-value";
  readout.textContent = disabled ? "—" : text(value);
  // Optional scale of numbers around the knob, like the volume knob; a click jumps there.
  const scale = [];
  if (marks) {
    const dial = document.createElement("div");
    dial.className = "knob-dial knob-dial-mini";
    for (let mark = min; mark <= max; mark += 1) {
      const number = document.createElement("span");
      number.className = `knob-mark${mark <= value && mark > min ? " on" : ""}`;
      number.textContent = markLabel(mark);
      const turn = ((-135 + ((mark - min) / (max - min)) * 270) * Math.PI) / 180;
      number.style.transform = `translate(${Math.sin(turn) * 34}px, ${-Math.cos(turn) * 34}px)`;
      scale.push(number);
      dial.append(number);
    }
    dial.append(ring);
    // Same layout as the volume knob: the scale on the left, name and value on the right.
    const side = document.createElement("div");
    side.className = "knob-side";
    side.append(readout, caption);
    unit.classList.add("with-scale");
    unit.append(dial, side);
  } else {
    unit.append(ring, caption, readout);
  }
  if (disabled) return unit;
  for (const [index, number] of scale.entries()) number.addEventListener("click", () => set(min + index));

  let current = value;
  let sending = Promise.resolve();
  const set = (next) => {
    next = Math.max(min, Math.min(max, next));
    if (next === current) return;
    current = next;
    knob.style.setProperty("--angle", angle(next));
    readout.textContent = text(next);
    scale.forEach((number, index) => number.classList.toggle("on", min + index <= next && min + index > min));
    // Requests go out one after another, so the last position wins.
    sending = sending
      .then(() => apply(next))
      .then((audio) => {
        if (audio) state.audio = audio;
      })
      .catch((error) => show(String(error), true));
  };
  turnable(knob, () => current, (next) => set(next), (max - min) / step, step);
  if (reset !== undefined) knob.addEventListener("dblclick", () => set(reset));
  return unit;
}

// A mouse cannot turn a knob, so dragging vertically over it stands in for turning.
// Turning a knob with the mouse: dragging clockwise around it raises the value,
// anticlockwise lowers it, and the wheel does the same (up raises). `positions`
// is how many steps the 270-degree sweep holds, so the pointer follows the mark.
// True while a knob is being turned, so re-rendering does not replace it mid-turn.
let turningKnob = false;

function turnable(knob, read, write, positions, step = 1, onRelease = () => {}) {
  const degreesPerStep = 270 / positions;
  let last = null;
  let turned = 0;
  const angleOf = (event) => {
    const box = knob.getBoundingClientRect();
    return (Math.atan2(event.clientY - (box.top + box.height / 2), event.clientX - (box.left + box.width / 2)) * 180) / Math.PI;
  };
  knob.addEventListener("pointerdown", (event) => {
    last = angleOf(event);
    turned = 0;
    turningKnob = true;
    knob.setPointerCapture(event.pointerId);
  });
  knob.addEventListener("pointermove", (event) => {
    if (last === null) return;
    const angle = angleOf(event);
    // Screen angles grow clockwise; unwrap the jump across ±180 degrees.
    let delta = angle - last;
    if (delta > 180) delta -= 360;
    if (delta < -180) delta += 360;
    last = angle;
    turned += delta;
    const steps = Math.trunc(turned / degreesPerStep);
    if (steps !== 0) {
      turned -= steps * degreesPerStep;
      write(read() + steps * step);
    }
  });
  const stop = () => {
    if (last === null) return;
    last = null;
    turningKnob = false;
    onRelease();
  };
  knob.addEventListener("pointerup", stop);
  knob.addEventListener("pointercancel", stop);
  knob.addEventListener(
    "wheel",
    (event) => {
      event.preventDefault();
      write(read() + (event.deltaY < 0 ? step : -step));
    },
    { passive: false },
  );
}

function makeRotary(knob) {
  // The knob follows the pointer at once; the system catches up behind it.
  let target = null;
  const show = (steps) => {
    knob.style.setProperty("--angle", `${-135 + (steps / VOLUME_STEPS) * 270}deg`);
    const unit = knob.closest(".knob-unit");
    unit?.querySelectorAll(".knob-mark").forEach((mark, value) => mark.classList.toggle("on", value > 0 && value <= steps));
    const number = unit?.querySelector(".knob-value");
    if (number) number.textContent = steps;
  };
  turnable(
    knob,
    () => target ?? state.audio.steps,
    (steps) => {
      target = Math.max(0, Math.min(VOLUME_STEPS, steps));
      show(target);
      setVolume(target);
    },
    VOLUME_STEPS,
    1,
    () => {
      target = null;
      renderBody();
    },
  );
  // A double click on the knob toggles mute, like pressing a real volume knob.
  knob.addEventListener("dblclick", async () => {
    const muted = !state.audio.muted;
    try {
      await invoke("set_muted", { muted });
      state.audio.muted = muted;
      renderScreen();
      renderBody();
    } catch (error) {
      show(String(error), true);
    }
  });
}

// Dragging a key with the mouse onto another position moves it there; the keys
// in between shift over, so the grid is reordered rather than swapped. Dropped
// on another panel's tab, it moves to that panel's first free key. `reorder`
// is off for the Config miniatures, which only move to another panel.
function makeDraggable(key, tab, slot, reorder) {
  let start = null;
  let target = null;
  const clearTarget = () => {
    target?.classList.remove("is-reorder-target", "is-drop-target");
    target = null;
  };
  key.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    start = { x: event.clientX, y: event.clientY, dragging: false };
    key.setPointerCapture(event.pointerId);
  });
  key.addEventListener("pointermove", (event) => {
    if (!start) return;
    const dx = event.clientX - start.x;
    const dy = event.clientY - start.y;
    if (!start.dragging && Math.hypot(dx, dy) < 6) return;
    start.dragging = true;
    key.classList.add("is-dragging");
    // Smaller and see-through while it travels, so the place it would land
    // on stays visible under it.
    key.style.transform = `translate(${dx}px, ${dy}px) scale(0.72)`;
    const onTab = keyTabAt(event.clientX, event.clientY);
    const panel = onTab?.accepts && onTab.tab !== tab ? onTab.element : null;
    const under = !panel && reorder ? keyAtPoint(event.clientX, event.clientY) : null;
    const next = panel ?? (under && under !== key ? under : null);
    if (next !== target) {
      clearTarget();
      target = next;
      target?.classList.add(panel ? "is-drop-target" : "is-reorder-target");
    }
  });
  const finish = async () => {
    if (!start) return;
    const wasDragging = start.dragging;
    const panel = target?.dataset.slot === undefined ? target?.dataset.tab : undefined;
    const to = target && !panel ? Number(target.dataset.slot) : null;
    start = null;
    clearTarget();
    key.classList.remove("is-dragging");
    key.style.transform = "";
    if (!wasDragging) return;
    key.dataset.dragged = "1";
    if (panel) return moveKey(tab, slot, panel);
    if (to === null || to === slot) return;
    try {
      Object.assign(state, await invoke("move_button", { tab, from: slot, to }));
      renderBody();
    } catch (error) {
      show(String(error), true);
    }
  };
  key.addEventListener("pointerup", finish);
  key.addEventListener("pointercancel", finish);
}

// ---------- Actions ----------

async function setVolume(steps) {
  const clamped = Math.max(0, Math.min(VOLUME_STEPS, steps));
  if (clamped === state.audio.steps && !state.audio.muted) return;
  try {
    // The core also unmutes: turning the volume always brings the sound back.
    await invoke("set_volume", { steps: clamped });
    state.audio.steps = clamped;
    state.audio.muted = false;
    renderScreen();
    if (!turningKnob) renderBody();
  } catch (error) {
    show(String(error), true);
  }
}

async function onKeyPressed(ref, key) {
  if (currentTab === "config") return;
  key.classList.add("is-pressed");
  setTimeout(() => key.classList.remove("is-pressed"), 160);
  // A note comes back when the key did its work on the other computer.
  const note = await run("press_button", { tab: ref.tab, slot: ref.slot });
  if (typeof note === "string") show(note);
}

function keyAtPoint(x, y) {
  return document.elementsFromPoint(x, y).find((element) => element.classList?.contains("key"));
}

// Where a drop lands: the key under the pointer, or else the first empty key of
// the tab, so a drop anywhere on the panel programs a key.
function dropTarget(x, y) {
  const key = keyAtPoint(x, y);
  if (key) return key;
  return body.querySelector(".key.is-empty");
}

// The tab button, or Config panel chip, under the pointer. `accepts` tells
// whether its panel holds keys of its own: Favorites and Config do not.
function keyTabAt(x, y) {
  const element = document
    .elementsFromPoint(x, y)
    .find((item) => item.dataset?.tab && (item.classList.contains("tab") || item.classList.contains("panel-chip")));
  if (!element) return null;
  const tab = element.dataset.tab;
  return { element, tab, accepts: tab !== "favorites" && tab !== "config" };
}

// Moves a key to the first free key of another panel and shows it there.
async function moveKey(from, slot, to) {
  try {
    const result = await invoke("transfer_button", { tab: from, slot, to, keep: false });
    Object.assign(state, result.state);
    if (currentTab === "config") {
      Object.assign(editing, { tab: to, view: to, slot: result.slot });
      draft.key = null;
    } else {
      currentTab = to;
    }
    render();
    show(`Moved "${buttonAt(to, result.slot)?.title}" to ${labelOf(to)}, key ${result.slot + 1}`);
  } catch (error) {
    show(String(error), true);
  }
}

// A drop on a panel's tab button programs that panel's first empty key, from
// whatever tab is showing. Favorites and Config hold no keys of their own.
// `undefined` when the pointer is not on a tab button.
function tabDropPlace(x, y) {
  const onTab = keyTabAt(x, y);
  if (!onTab) return undefined;
  const { element: button, tab } = onTab;
  if (!onTab.accepts) return { refused: true };
  const used = new Set(state.buttons.filter((key) => key.tab === tab).map((key) => key.slot));
  const slot = Array.from({ length: slotsOf(tab) }, (_, index) => index).find((index) => !used.has(index));
  return { element: button, tab, slot, onTab: true, full: slot === undefined };
}

// Where a drop programs a key: on a tab button, that panel's first empty key;
// on a panel, its key (or first empty one); in Config, the miniature under the
// pointer of the panel being edited.
function dropPlace(x, y) {
  const onTab = tabDropPlace(x, y);
  if (onTab !== undefined) return onTab;
  if (currentTab === "favorites") return null;
  if (currentTab === "config") {
    const element = document.elementsFromPoint(x, y).find((item) => item.classList?.contains("slot") && item.dataset.tab);
    return element ? { element, tab: element.dataset.tab, slot: Number(element.dataset.slot) } : null;
  }
  const element = dropTarget(x, y);
  return element ? { element, tab: currentTab, slot: Number(element.dataset.slot) } : null;
}

function clearDropTargets() {
  document.querySelectorAll(".is-drop-target").forEach((key) => key.classList.remove("is-drop-target"));
}

// Drops arrive as positions in physical pixels. Files and shortcuts carry paths;
// links and images dragged from a browser carry a web address.
function listenToDrops() {
  const scale = () => window.devicePixelRatio || 1;
  const hover = (x, y) => {
    clearDropTargets();
    const place = dropPlace(x / scale(), y / scale());
    if (place && !place.full) place.element?.classList.add("is-drop-target");
  };
  const drop = async (x, y, paths, url) => {
    clearDropTargets();
    const place = dropPlace(x / scale(), y / scale());
    if (place?.refused) {
      show("Drop on the tab of a panel with keys, not on Favorites or Config.", true);
      return;
    }
    if (place?.full) {
      show(`Every key on "${tabName(state.tabs.find((tab) => tab.id === place.tab))}" is in use. Clear one in Config first.`, true);
      return;
    }
    if (!place) {
      if (currentTab === "config") show("Drop on one of the key miniatures.", true);
      else if (currentTab !== "favorites") show("Every key on this tab is in use. Clear one in Config first.", true);
      return;
    }
    const { tab, slot } = place;
    if (currentTab === "config" && !place.onTab) {
      Object.assign(editing, { tab, slot });
      draft.key = null;
    }
    const done = url
      ? await run("assign_url", { tab, slot, url }, `Linked key ${slot + 1} to ${url}`)
      : await run("assign_drop", { tab, slot, paths });
    // Dropped on a tab button: show the panel that received the key.
    if (done && place.onTab && currentTab !== tab) {
      currentTab = tab;
      render();
    }
  };

  // Files, shortcuts and browser links, on Windows and macOS alike.
  listen("pad://drop", (event) => {
    const step = event.payload;
    if (step.kind === "over") hover(step.x, step.y);
    if (step.kind === "leave") clearDropTargets();
    if (step.kind === "drop") drop(step.x, step.y, step.paths, step.url);
  });
}

// ---------- Config panel ----------
//
// Laid out like the Stream Deck software: the panels on top, where the chosen
// one is renamed; its keys as they sit on the pad on the left; and an
// inspector for the chosen key on the right.

// The kinds of key the inspector offers, as tiles with an icon.
const ACTION_TILES = [
  ["launch", "App", '<rect x="4" y="4" width="16" height="16" rx="4"/><path d="M9.5 8.5l6 3.5-6 3.5z"/>'],
  ["url", "Website", '<circle cx="12" cy="12" r="8.5"/><path d="M3.5 12h17M12 3.5c2.4 2.5 3.5 5.3 3.5 8.5s-1.1 6-3.5 8.5c-2.4-2.5-3.5-5.3-3.5-8.5s1.1-6 3.5-8.5z"/>'],
  ["volume_up", "Vol +", BUILTIN_ICONS.volume_up],
  ["volume_down", "Vol −", BUILTIN_ICONS.volume_down],
  ["mute", "Mute", BUILTIN_ICONS.mute],
];

// What was typed in the inspector and not saved yet, so a refresh of the
// panel (a star, a lock) does not lose it. `key` is "<tab>/<slot>".
const draft = { key: null, type: "launch", title: "", target: "" };
// Ticking keys to clear many at once.
const picking = { on: false, keys: new Set() };

function el(tag, className, text) {
  const element = document.createElement(tag);
  if (className) element.className = className;
  if (text !== undefined) element.textContent = text;
  return element;
}

function actionButton(label, className, action) {
  const control = el("button", `btn ${className}`.trim(), label);
  control.type = "button";
  control.addEventListener("click", action);
  return control;
}

// A labelled form control; `extras` sit on the label row, to its right.
function field(labelText, control, ...extras) {
  const wrapper = el("div", "field");
  const label = el("label", "", labelText);
  control.id ||= `field-${labelText.toLowerCase().replace(/\s+/g, "-")}`;
  label.htmlFor = control.id;
  if (extras.length) {
    const head = el("div", "field-head");
    head.append(label, ...extras);
    wrapper.append(head, control);
  } else {
    wrapper.append(label, control);
  }
  return wrapper;
}

function select(options, value) {
  const control = el("select", "control");
  for (const [optionValue, text] of options) {
    const option = el("option", "", text);
    option.value = optionValue;
    control.append(option);
  }
  control.value = value;
  return control;
}

// A row of buttons that behaves like a <select>: it has a `value` and fires
// "change" when another button is chosen.
function segmented(options, initial) {
  const group = document.createElement("div");
  group.className = "segmented";
  group.setAttribute("role", "radiogroup");
  let value = initial;
  const paint = () => {
    for (const control of group.children) control.classList.toggle("is-active", control.dataset.value === value);
  };
  for (const [id, label] of options) {
    const control = document.createElement("button");
    control.type = "button";
    control.dataset.value = id;
    control.textContent = label;
    control.addEventListener("click", () => {
      if (id === value) return;
      value = id;
      paint();
      group.dispatchEvent(new Event("change"));
    });
    group.append(control);
  }
  Object.defineProperty(group, "value", {
    get: () => value,
    set: (next) => {
      value = next;
      paint();
    },
  });
  paint();
  return group;
}

function renderEditor() {
  if (editing.view !== "favorites") editing.view = editing.tab;
  const editor = el("div", "editor");
  const work = el("div", "editor-work");
  work.append(renderCanvas(), renderInspector());
  editor.append(renderPanelBar(), work);
  return editor;
}

// Shows another panel's keys in the editor.
function choosePanel(id) {
  picking.keys.clear();
  editing.view = id;
  if (id === "favorites") {
    const first = state.favorites[0];
    if (first) Object.assign(editing, { tab: first.tab, slot: first.slot });
  } else {
    editing.tab = id;
    editing.slot = Math.min(editing.slot, slotsOf(id) - 1);
  }
  draft.key = null;
  render();
}

// The panels, in the two rows of the tab bar, and the chosen one's name.
function renderPanelBar() {
  const bar = el("section", "panel panel-bar");
  const chooser = el("div", "panel-chooser");
  const chip = (tab) => {
    const control = el("button", `panel-chip${tab.id === editing.view ? " is-active" : ""}${tab.label ? "" : " is-unnamed"}`);
    control.type = "button";
    control.innerHTML = tabMarkup(tab);
    control.dataset.tab = tab.id;
    control.addEventListener("click", () => choosePanel(tab.id));
    return control;
  };
  for (const list of [state.tabs.filter((tab) => !tab.custom && tab.id !== "config"), state.tabs.filter((tab) => tab.custom)]) {
    const row = el("div", "panel-chips");
    row.append(...list.map(chip));
    chooser.append(row);
  }

  const tab = state.tabs.find((item) => item.id === editing.view);
  const name = el("input", "control");
  Object.assign(name, {
    id: "tab-name",
    type: "text",
    spellcheck: false,
    maxLength: 16,
    value: tab?.label ?? "",
    placeholder: tab ? tab.default_label || tabName(tab) : "",
  });
  name.addEventListener("keydown", (event) => {
    if (event.key === "Enter") name.blur();
    if (event.key === "Escape") {
      name.value = tab?.label ?? "";
      name.blur();
    }
  });
  // Saved when the field is left or Enter is pressed.
  name.addEventListener("change", () => {
    const value = name.value.trim();
    if (!tab || value === tab.label) return;
    run("rename_tab", { tab: tab.id, name: value }, value ? `Tab renamed to "${value}"` : "Tab name reset");
  });
  // Favorites always keeps its name.
  const fixed = editing.view === "favorites";
  if (fixed) Object.assign(name, { value: "Favorites", disabled: true });
  const naming = el("div", "panel-naming");
  naming.append(
    field("Tab name", name),
    el("p", "field-hint", fixed ? "Favorites keeps its name." : "Left empty, the tab shows its default name."),
  );
  bar.append(chooser, naming);
  return bar;
}

// The chosen panel's keys, laid out like on the pad.
function renderCanvas() {
  const section = el("section", "panel canvas");
  const head = el("div", "canvas-head");
  head.append(el("h2", "panel-title", editing.view === "favorites" ? "Starred keys" : labelOf(editing.view)));

  const tools = el("div", "canvas-tools");
  tools.append(
    actionButton(picking.on ? "Done" : "Select", `btn-small${picking.on ? " is-on" : ""}`, () => {
      picking.on = !picking.on;
      picking.keys.clear();
      render();
    }),
  );
  // Favorites shows its whole grid: the starred keys first, then empty places.
  const refs =
    editing.view === "favorites"
      ? Array.from({ length: slotsOf("favorites") }, (_, position) => state.favorites[position] ?? null)
      : Array.from({ length: slotsOf(editing.tab) }, (_, slot) => ({ tab: editing.tab, slot }));
  if (picking.on) {
    const all = actionButton("All", "btn-small", () => {
      for (const { tab, slot } of refs.filter(Boolean)) if (buttonAt(tab, slot) && !isProtected(tab, slot)) picking.keys.add(`${tab}/${slot}`);
      render();
    });
    const clear = actionButton(`Clear (${picking.keys.size})`, "btn-small btn-danger", async () => {
      const keys = [...picking.keys].map((id) => {
        const [tab, slot] = id.split("/");
        return { tab, slot: Number(slot) };
      });
      try {
        const result = await invoke("clear_buttons", { keys });
        Object.assign(state, result.state);
        picking.keys.clear();
        picking.on = false;
        draft.key = null;
        render();
        show(`Cleared ${result.cleared} key${result.cleared === 1 ? "" : "s"}`);
      } catch (error) {
        show(String(error), true);
      }
    });
    clear.disabled = picking.keys.size === 0;
    tools.append(all, clear);
  }
  head.append(tools);

  const grid = el("div", `canvas-grid${editing.view === "home" ? " is-home" : ""}`);
  refs.forEach((ref, position) => grid.append(ref ? canvasKey(ref.tab, ref.slot, position) : emptyFavorite(position)));

  const foot = el("div", "canvas-foot");
  foot.append(
    el(
      "p",
      "field-hint",
      picking.on
        ? "Tick the keys to clear."
        : editing.view === "favorites"
        ? "Starred keys of every panel. Editing one here changes it on its own panel."
        : "Click a key to edit it. Drop a shortcut, file or web link on a key to program it.",
    ),
    actionButton("Settings folder", "btn-small btn-link", () => run("open_config_folder")),
  );
  section.append(head, grid, foot);
  return section;
}

// A free place on Favorites: it fills when a key on any panel gets its star.
function emptyFavorite(position) {
  const place = el("div", "slot is-free");
  place.innerHTML = `<span class="slot-number">${position + 1}</span>`;
  place.title = "Star a key on any panel to show it here";
  return place;
}

// A miniature key: its picture, icon or initials, and its number.
function canvasKey(tab, slot, position) {
  const used = buttonAt(tab, slot);
  const id = `${tab}/${slot}`;
  const choice = el("button", `slot${used ? " is-set" : ""}${tab === editing.tab && slot === editing.slot ? " is-active" : ""}`);
  choice.type = "button";
  choice.dataset.tab = tab;
  choice.dataset.slot = String(slot);
  const picture = state.backgrounds?.[id];
  if (picture) choice.style.backgroundImage = `url("${picture}")`;
  const number = editing.view === "favorites" ? position + 1 : slot + 1;
  const icon = used && (!picture || used.icon) ? `<span class="slot-icon">${iconMarkup(tab, slot, used)}</span>` : "";
  choice.innerHTML = `${icon}<span class="slot-number">${number}</span>`;
  choice.title = used ? `${used.title}${editing.view === "favorites" ? ` (${labelOf(tab)})` : ""}` : `Empty key ${number}`;
  if (picking.on) {
    // Only used keys that may be cleared can be ticked.
    const allowed = used && !isProtected(tab, slot);
    const box = el("span", `slot-check${picking.keys.has(id) ? " is-checked" : ""}${allowed ? "" : " is-locked"}`);
    box.innerHTML = allowed ? '<svg viewBox="0 0 24 24"><path d="M5 12.5l4.5 4.5L19 7.5"/></svg>' : used ? `<svg viewBox="0 0 24 24">${TOOL_ICONS.locked}</svg>` : "";
    choice.append(box);
    choice.addEventListener("click", () => {
      if (!allowed) return;
      if (picking.keys.has(id)) picking.keys.delete(id);
      else picking.keys.add(id);
      render();
    });
    return choice;
  }
  choice.addEventListener("click", () => {
    // The click that ends a drag onto another panel does not choose the key.
    if (choice.dataset.dragged) return delete choice.dataset.dragged;
    // A second click on the same key soon after opens it, like on the pad. The
    // first click redraws the miniatures, so the browser's dblclick never comes.
    const now = Date.now();
    const again = lastCanvasClick.id === `${tab}/${slot}` && now - lastCanvasClick.at < 450;
    lastCanvasClick = again ? { id: "", at: 0 } : { id: `${tab}/${slot}`, at: now };
    if (again && used) {
      return run("press_button", { tab, slot }).then((note) => typeof note === "string" && show(note));
    }
    Object.assign(editing, { tab, slot });
    draft.key = null;
    render();
  });
  if (used) makeDraggable(choice, tab, slot, false);
  return choice;
}

let lastCanvasClick = { id: "", at: 0 };

// Everything about the chosen key: what it does, its title and address, its
// star and lock, and where else it can go.
function renderInspector() {
  const section = el("section", "panel inspector");
  if (editing.view === "favorites" && state.favorites.length === 0) {
    section.append(el("h2", "panel-title", "Key"), el("p", "field-hint", "Star a key on any panel to edit it from here."));
    return section;
  }
  const { tab, slot } = editing;
  const id = `${tab}/${slot}`;
  const button = buttonAt(tab, slot);
  if (draft.key !== id) {
    Object.assign(draft, {
      key: id,
      type: button?.action.type ?? "launch",
      title: button?.title ?? "",
      target: (button && reference(button.action)) ?? "",
    });
  }

  // Header: the key as it looks, its name and place, star and padlock.
  const head = el("div", "inspector-head");
  const preview = el("div", `inspector-preview slot${button ? " is-set" : ""}`);
  const picture = state.backgrounds?.[id];
  if (picture) preview.style.backgroundImage = `url("${picture}")`;
  if (!button) preview.innerHTML = '<span class="slot-icon"><svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14"/></svg></span>';
  else if (!picture || button.icon) preview.innerHTML = `<span class="slot-icon">${iconMarkup(tab, slot, button)}</span>`;
  const heading = el("div", "inspector-heading");
  heading.append(el("strong", "", button?.title || "Empty key"), el("span", "", `${labelOf(tab)} · key ${slot + 1}`));
  head.append(preview, heading);
  if (button) {
    const favorite = Boolean(button.favorite);
    const locked = Boolean(button.locked);
    const flags = (nextFavorite, nextLocked, message) => run("set_flags", { tab, slot, favorite: nextFavorite, locked: nextLocked }, message);
    const toggle = (icon, on, label, action) => {
      const control = el("button", `icon-toggle${on ? " is-on" : ""}`);
      control.type = "button";
      control.title = label;
      control.setAttribute("aria-label", label);
      control.setAttribute("aria-pressed", String(on));
      control.innerHTML = `<svg viewBox="0 0 24 24">${TOOL_ICONS[icon]}</svg>`;
      control.addEventListener("click", action);
      return control;
    };
    head.append(
      toggle("favorite", favorite, favorite ? "Remove from Favorites" : "Add to Favorites", () =>
        flags(!favorite, locked, favorite ? "Removed from Favorites" : "Added to Favorites"),
      ),
      toggle(locked ? "locked" : "unlocked", locked, locked ? "Unlock: allow clearing" : "Lock: prevent clearing", () =>
        flags(favorite, !locked, locked ? "Unlocked" : "Locked"),
      ),
    );
  }

  // What the key does.
  const tiles = el("div", "action-tiles");
  tiles.setAttribute("role", "radiogroup");
  tiles.setAttribute("aria-label", "What the key does");
  for (const [type, label, icon] of ACTION_TILES) {
    const tile = el("button", `action-tile${draft.type === type ? " is-active" : ""}`);
    tile.type = "button";
    tile.setAttribute("role", "radio");
    tile.setAttribute("aria-checked", String(draft.type === type));
    tile.innerHTML = `<svg viewBox="0 0 24 24">${icon}</svg><span>${label}</span>`;
    tile.addEventListener("click", () => {
      if (draft.type === type) return;
      draft.type = type;
      if (!needsTarget(type)) draft.target = "";
      render();
    });
    tiles.append(tile);
  }

  const example = ACTION_EXAMPLES[draft.type] ?? ACTION_EXAMPLES.launch;
  const input = (value, placeholder, store) => {
    const control = el("input", "control");
    Object.assign(control, { type: "text", spellcheck: false, value, placeholder });
    control.addEventListener("input", () => store(control.value));
    control.addEventListener("keydown", (event) => {
      if (event.key === "Enter") saveKey();
    });
    return control;
  };
  const title = input(draft.title, example.title, (value) => (draft.title = value));
  title.id = "key-title";
  const fields = el("div", "inspector-fields");
  fields.append(field("Title", title));
  if (needsTarget(draft.type)) {
    const target = input(draft.target, example.target, (value) => (draft.target = value));
    target.id = "key-target";
    const extras = [];
    if (button && reference(button.action)) {
      const copy = el("button", "link-button", "Copy");
      copy.type = "button";
      copy.title = "Copy the saved path or address";
      copy.addEventListener("click", () => run("copy_text", { text: reference(button.action) }, "Copied"));
      extras.push(copy);
    }
    fields.append(field(draft.type === "url" ? "Web address" : "Application, file or folder", target, ...extras));
  }
  // A key made on the other computer may have no program here yet: say which
  // one it opens there, so the matching one is chosen here.
  const elsewhere = draft.type === "launch" && button && !reference(button.action) ? Object.entries(button.other_os ?? {}) : [];
  const OS_NAMES = { windows: "Windows", macos: "the Mac" };
  fields.append(
    el(
      "p",
      "field-hint",
      elsewhere.length
        ? `On ${OS_NAMES[elsewhere[0][0]] ?? elsewhere[0][0]} this key opens ${elsewhere[0][1]}. Choose the program for this computer.`
        : example.hint,
    ),
  );

  async function saveKey() {
    const action = { type: draft.type };
    const value = draft.target.trim();
    if (needsTarget(draft.type) && !value) {
      show(draft.type === "url" ? "Type a web address, for example clarin.com" : "Type the application to open", true);
      return;
    }
    if (draft.type === "launch") action.target = value;
    if (draft.type === "url") action.url = value;
    // The core fills in a missing title, https:// and the application icon.
    const result = await run("set_button", { button: { tab, slot, title: draft.title.trim(), icon: null, action } });
    if (result) {
      draft.key = null;
      render();
      show(`Saved "${buttonAt(tab, slot)?.title}" on key ${slot + 1}`);
    }
  }

  const actions = el("div", "actions");
  const save = actionButton(button ? "Save" : "Create key", "btn-primary", saveKey);
  const test = actionButton("Test", "", async () => {
    const note = await run("press_button", { tab, slot });
    if (typeof note === "string") show(note);
  });
  test.disabled = !button;
  test.title = button ? "Run the saved key" : "Save the key first";
  const clear = actionButton("Clear", "btn-danger", async () => {
    draft.key = null;
    await run("clear_button", { tab, slot }, "Key cleared");
  });
  clear.disabled = !button || isProtected(tab, slot);
  if (button && isProtected(tab, slot)) clear.title = button.locked ? "Unlock the key to clear it" : "The audio keys always stay";
  const close = actionButton("Close app", "", () => closeApp(tab, slot));
  close.title = "Close the program of this key, on the computer that runs it";
  actions.append(save, test, ...(button && state.closable.includes(id) ? [close] : []), clear);

  section.append(head, tiles, fields, actions);

  // Moving or copying the key to another panel.
  if (button) {
    const panels = state.tabs.filter((item) => !["favorites", "config", tab].includes(item.id));
    const where = select(
      panels.map((item) => [item.id, tabName(item)]),
      panels[0]?.id,
    );
    where.id = "send-to";
    where.setAttribute("aria-label", "Panel to send the key to");
    const send = el("div", "send-row");
    send.append(
      el("span", "send-label", "Send to"),
      where,
      actionButton("Move", "btn-small", () => sendKey(where.value, false)),
      actionButton("Copy", "btn-small", () => sendKey(where.value, true)),
    );
    section.append(send);
  }
  return section;
}

// Moves or copies the key being edited to the first free key of another panel.
async function sendKey(to, keep) {
  try {
    const result = await invoke("transfer_button", { tab: editing.tab, slot: editing.slot, to, keep });
    Object.assign(state, result.state);
    Object.assign(editing, { tab: to, view: to, slot: result.slot });
    draft.key = null;
    render();
    show(`${keep ? "Copied" : "Moved"} "${buttonAt(to, result.slot)?.title}" to ${labelOf(to)}, key ${result.slot + 1}`);
  } catch (error) {
    show(String(error), true);
  }
}

// An example for every kind of key, shown as placeholders and a hint line.
const ON_MAC = navigator.userAgent.includes("Mac");
const ACTION_EXAMPLES = {
  launch: {
    title: ON_MAC ? "Calculator" : "Notepad",
    target: ON_MAC ? "/System/Applications/Calculator.app" : "C:\\Windows\\System32\\notepad.exe",
    hint: ON_MAC
      ? "Example: /System/Applications/Calculator.app. Or drop an application on a key instead."
      : "Example: C:\\Windows\\System32\\notepad.exe. Or drop a desktop shortcut on a key instead.",
  },
  url: {
    title: "Clarín",
    target: "clarin.com",
    hint: "Example: clarin.com. https:// is added for you; the title defaults to the site name.",
  },
  volume_up: { title: "Volume +", target: "No address needed", hint: "Raises the system volume one step and unmutes." },
  volume_down: { title: "Volume -", target: "No address needed", hint: "Lowers the system volume one step and unmutes." },
  mute: { title: "Mute", target: "No address needed", hint: "Mutes or unmutes the system sound, keeping the volume level." },
};

function labelOf(tabId) {
  const tab = state.tabs.find((item) => item.id === tabId);
  return tab ? tabName(tab) : tabId;
}

function needsTarget(type) {
  return type === "launch" || type === "url";
}

// ---------- Start ----------

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape") invoke("hide_panel");
});

// The layout shared with the other computer: a dot that is green when it is in
// step, amber with the reason when it is not.
function renderSync() {
  const badge = document.getElementById("sync-status");
  const status = state.sync ?? "";
  badge.hidden = !status;
  const ok = status === "Synced";
  badge.classList.toggle("is-ok", ok);
  badge.textContent = ok ? "Synced" : "Not synced";
  badge.title = ok ? "The layout is shared with your other computer through GitHub" : status;
}

listen("pad://sync-status", (event) => {
  state.sync = event.payload;
  renderSync();
});

// A layout made on the other computer came in: reload everything.
listen("pad://state-changed", async () => {
  try {
    Object.assign(state, await invoke("get_state"));
    applyTheme();
    render();
  } catch (error) {
    show(String(error), true);
  }
});

listen("pad://audio-changed", (event) => {
  state.audio = event.payload;
  renderScreen();
  if (currentTab === "home" && !turningKnob) renderBody();
});

document.getElementById("speaker").addEventListener("click", toggleMute);
document.getElementById("quick-volume-speaker").addEventListener("click", toggleMute);
document.getElementById("quick-volume-slider").addEventListener("input", (event) => {
  const slider = event.target;
  slider.style.setProperty("--fill", `${(Number(slider.value) / VOLUME_STEPS) * 100}%`);
  setVolume(Number(slider.value));
});

async function toggleMute() {
  const muted = !state.audio.muted;
  try {
    await invoke("set_muted", { muted });
    state.audio.muted = muted;
    renderScreen();
    if (currentTab === "home") renderBody();
  } catch (error) {
    show(String(error), true);
  }
}

document.getElementById("window-minimize").addEventListener("click", () => invoke("hide_panel"));
document.getElementById("window-theme").addEventListener("click", async () => {
  const theme = state.theme === "light" ? "dark" : "light";
  try {
    Object.assign(state, await invoke("set_theme", { theme }));
  } catch (error) {
    show(String(error), true);
    return;
  }
  applyTheme();
});

function applyTheme() {
  document.documentElement.dataset.theme = state.theme === "light" ? "light" : "dark";
  const toLight = state.theme !== "light";
  const button = document.getElementById("window-theme");
  button.title = toLight ? "Switch to the light theme" : "Switch to the dark theme";
  button.setAttribute("aria-label", button.title);
}
document.getElementById("window-close").addEventListener("click", () => invoke("quit_app"));

async function start() {
  const loaded = await invoke("get_state");
  Object.assign(state, loaded);
  applyTheme();
  listenToDrops();
  render();
}

start().catch((error) => show(String(error), true));

// Hover labels. The system tooltip of a `title` seldom shows in this frameless
// window, so every control with a title shows it in a label of its own. The
// title moves to `data-tip`, so the system one does not show as well; code that
// sets a new title later is picked up on the next hover.
const tip = document.getElementById("tip");
let tipFor = null;
let tipTimer = 0;
function hideTip() {
  clearTimeout(tipTimer);
  tipFor = null;
  tip.classList.remove("is-shown");
}
function placeTip(element) {
  const gap = 6;
  const box = element.getBoundingClientRect();
  const size = tip.getBoundingClientRect();
  const left = Math.min(Math.max(box.left + box.width / 2 - size.width / 2, gap), window.innerWidth - size.width - gap);
  const below = box.bottom + gap;
  const top = below + size.height > window.innerHeight - gap ? box.top - size.height - gap : below;
  tip.style.left = `${left}px`;
  tip.style.top = `${Math.max(top, gap)}px`;
}
document.addEventListener("pointerover", (event) => {
  const element = event.target.closest?.("[title], [data-tip]");
  if (element === tipFor) return;
  hideTip();
  if (!element || event.buttons) return;
  if (element.title) {
    element.dataset.tip = element.title;
    element.removeAttribute("title");
  }
  const text = element.dataset.tip;
  if (!text) return;
  tipFor = element;
  tipTimer = setTimeout(() => {
    if (tipFor !== element || !element.isConnected) return;
    tip.textContent = text;
    placeTip(element);
    tip.classList.add("is-shown");
  }, 350);
});
document.addEventListener("pointerout", (event) => {
  if (tipFor && !tipFor.contains(event.relatedTarget)) hideTip();
});
for (const type of ["pointerdown", "wheel", "keydown"]) document.addEventListener(type, hideTip, true);
window.addEventListener("blur", hideTip);

// Moving the panel. Windows set not to show window contents while dragging
// moves a window only when it is dropped and draws an outline meanwhile, which
// a frameless panel does not show; there the panel follows the pointer itself.
async function moveItselfWhenDragged() {
  if (!(await invoke("panel_moves_itself").catch(() => false))) return;
  const handle = document.getElementById("window-move");
  handle.removeAttribute("data-tauri-drag-region");
  let dragging = false;
  let busy = false;
  let pending = false;
  const follow = async () => {
    if (busy) {
      pending = true;
      return;
    }
    busy = true;
    do {
      pending = false;
      await invoke("panel_drag_move").catch(() => {});
    } while (pending && dragging);
    busy = false;
  };
  handle.addEventListener("pointerdown", async (event) => {
    if (event.button !== 0) return;
    event.preventDefault();
    handle.setPointerCapture(event.pointerId);
    dragging = true;
    await invoke("panel_drag_start").catch(() => (dragging = false));
  });
  handle.addEventListener("pointermove", () => {
    if (dragging) follow();
  });
  const stop = () => {
    if (!dragging) return;
    dragging = false;
    invoke("panel_drag_end").catch(() => {});
  };
  handle.addEventListener("pointerup", stop);
  handle.addEventListener("pointercancel", stop);
  handle.addEventListener("lostpointercapture", stop);
}
moveItselfWhenDragged();

// A double click on the title strip would maximize the fixed-size panel; only dragging is wanted.
for (const type of ["mousedown", "mouseup"]) {
  document.querySelector(".brand").addEventListener(type, (event) => {
    if (event.detail > 1) event.stopPropagation();
  });
}
