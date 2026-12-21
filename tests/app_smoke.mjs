#!/usr/bin/env node
// WebDriver smoke test of the built desktop app: launch, visit each tab, change
// the notification choice, keep a usage log, read live state, quit. Needs
// tauri-driver and WebKitWebDriver on PATH and a graphical session (CI uses
// xvfb-run). Starts a real bigmand on a private socket. BIGMAN_SMOKE_SHOT=file.png
// keeps a picture of Overview.
//
//   node tests/app_smoke.mjs target/debug/bigman-app
import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";

const app = resolve(process.argv[2] ?? "target/debug/bigman-app");
const TABS = ["Overview", "Network", "Activity", "Inspect", "Protect", "Setup"];
const DRIVER = "http://127.0.0.1:4444";
const ELEMENT = "element-6066-11e4-a52e-4f735466cecf"; // W3C WebDriver element reference key

const runtime = process.env.XDG_RUNTIME_DIR ?? tmpdir();
const work = mkdtempSync(join(runtime, "bigman-smoke-"));
// The webview keeps its storage (the first-run note's "Got it") under the XDG
// folders; private ones make every run a fresh profile and leave yours alone.
const env = {
  ...process.env,
  BIGMAN_SOCKET: join(work, "run", "bigmand.sock"),
  XDG_DATA_HOME: join(work, "data"),
  XDG_CONFIG_HOME: join(work, "config"),
  XDG_CACHE_HOME: join(work, "cache"),
};
const children = [];
let session = null;
const start = (cmd, args) => {
  const child = spawn(cmd, args, { env, stdio: ["ignore", "inherit", "inherit"] });
  children.push(child);
  return child;
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function until(what, check, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    try {
      const value = await check();
      if (value) return value;
    } catch {
      // Not ready yet.
    }
    if (Date.now() > deadline) throw new Error(`Timed out waiting for ${what}`);
    await sleep(200);
  }
}

async function wd(method, path, body) {
  const response = await fetch(DRIVER + path, {
    method,
    headers: { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const json = await response.json();
  if (!response.ok) throw new Error(`${method} ${path}: ${JSON.stringify(json.value)}`);
  return json.value;
}

try {
  start(join(dirname(app), "bigmand"), ["--state", join(work, "state")]);
  start("tauri-driver", []);
  await until("tauri-driver", async () => (await fetch(`${DRIVER}/status`)).ok);

  const { sessionId } = await wd("POST", "/session", {
    capabilities: { alwaysMatch: { "tauri:options": { application: app, args: ["--socket", env.BIGMAN_SOCKET] } } },
  });
  session = `/session/${sessionId}`;
  const s = session;
  const find = async (xpath) => (await wd("POST", `${s}/element`, { using: "xpath", value: xpath }))[ELEMENT];
  // WebKitWebDriver's element-text endpoint is unreliable mid-animation; read the DOM.
  const textOf = (css) =>
    wd("POST", `${s}/execute/sync`, { script: "return document.querySelector(arguments[0])?.textContent?.trim() ?? null", args: [css] });
  const click = async (id) => wd("POST", `${s}/element/${id}/click`, {});

  const tabButton = (tab) => find(`//nav//button[.//span[normalize-space()='${tab}']]`);
  try {
    // A debug build drawing without a GPU on a shared CI runner takes a while to start.
    await until("the app to render", () => tabButton("Overview"), 90_000);
  } catch (error) {
    const page = await wd("POST", `${s}/execute/sync`, {
      script: "return location.href + '\\n' + document.documentElement.outerHTML.slice(0, 2000)",
      args: [],
    }).catch((e) => String(e));
    console.error(`Page at timeout:\n${page}`);
    // Importing the page's script again gives the error it stopped on, if it did:
    // a module that failed to load fails the same way every time it is asked for.
    const script = await wd("POST", `${s}/execute/async`, {
      script:
        "const done = arguments[arguments.length - 1];" +
        "const src = document.querySelector('script[type=module]')?.src;" +
        "if (!src) done('no module script in the page');" +
        "else import(src).then(() => done('the script loaded without an error'), (e) => done(String((e && e.stack) || e)));",
      args: [],
    }).catch((e) => String(e));
    console.error(`The page's script: ${script}`);
    throw error;
  }
  for (const tab of TABS) {
    await click(await tabButton(tab));
    await until(`${tab} page`, async () => (await textOf("main h1")) === tab);
    console.log(`visited ${tab}`);
  }

  // Overview leads with how much may interrupt you, and the choice is kept.
  await click(await tabButton("Overview"));
  await until("Important only, chosen from the start", () => find("//main//button[@role='radio'][@aria-checked='true'][normalize-space()='Important only']"), 30_000);
  await click(await find("//main//button[@role='radio'][normalize-space()='Quiet']"));
  await until("Quiet to be kept", () => find("//main//button[@role='radio'][@aria-checked='true'][normalize-space()='Quiet']"));
  console.log("turned notifications down from Overview");
  if (process.env.BIGMAN_SMOKE_SHOT) writeFileSync(process.env.BIGMAN_SMOKE_SHOT, Buffer.from(await wd("GET", `${s}/screenshot`), "base64"));
  // The rest of the page is one button away.
  await click(await find("//main//button[normalize-space()='Show more']"));
  await until("the status tiles", () => find("//main//section[@aria-label='Status']"));
  await click(await find("//main//button[normalize-space()='Show less']"));
  console.log("opened and closed the rest of Overview");

  // Stopping is offered in Setup too, for desktops without a tray (not clicked:
  // it quits the app).
  await click(await tabButton("Setup"));
  await until("the stop control", () => find("//main//button[normalize-space()='Stop background checks…']"), 30_000);
  console.log("Setup offers Stop background checks");

  // The usage log is off until it is turned on; then the views shown reach its file.
  const usage = join(work, "state", "usage.jsonl");
  if (existsSync(usage)) throw new Error("The usage log was written before it was turned on");
  await click(await find("//main//*[@role='tab' or self::button][normalize-space()='Settings']"));
  await click(await until("the usage log's switch", () => find("//main//button[@id=//label[normalize-space()='Keep a usage log']/@for]"), 30_000));
  await until("the usage log", () => readFileSync(usage, "utf8").includes('"kind":"view"'), 30_000);
  console.log("the usage log records the view in front once it is on");

  // Live collection reaches the webview: the Network tab lists this machine's
  // listeners (or says there are none) and the Activity tab shows its timeline.
  await click(await tabButton("Network"));
  await until("network tables", async () => (await textOf("#listeners")) === "Listening right now", 30_000);
  const hasListeners = await wd("POST", `${s}/execute/sync`, {
    script: "return !!document.querySelector('[aria-label=\"Listening programs\"]') || /No program is listening/.test(document.body.textContent)",
    args: [],
  });
  if (!hasListeners) throw new Error("Network shows neither listeners nor the empty state");
  console.log("Network lists listening programs from the daemon");

  await wd("DELETE", s);
  session = null;
  console.log("PASS: launched, visited every tab, turned notifications down, opened the rest of Overview, found the stop control, kept a usage log, read live network state, quit");
} finally {
  // Deleting the session closes the app window, even after a failure.
  if (session) await wd("DELETE", session).catch(() => undefined);
  for (const child of children.reverse()) child.kill("SIGINT");
  await sleep(300);
  rmSync(work, { recursive: true, force: true });
}
