import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { get } from 'node:http';
import { writeFile } from 'node:fs/promises';
import { createServer } from 'node:net';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { promisify } from 'node:util';

const [exe, output] = process.argv.slice(2);
assert.ok(exe && output);
const runPowerShell = promisify(execFile);
const closer = fileURLToPath(new URL('./measure-studio-process.ps1', import.meta.url));

async function debuggerPort() {
  const socket = createServer();
  await new Promise((resolve, reject) => socket.once('error', reject).listen(0, '127.0.0.1', resolve));
  const { port } = socket.address();
  await new Promise((resolve) => socket.close(resolve));
  return port;
}

function listTargets(port) {
  return new Promise((resolve, reject) => {
    const request = get(`http://127.0.0.1:${port}/json/list`, { agent: false, timeout: 300 }, (response) => {
      let body = '';
      response.setEncoding('utf8').on('data', (chunk) => { body += chunk; });
      response.once('end', () => {
        try { resolve(JSON.parse(body)); } catch (error) { reject(error); }
      });
      response.once('error', reject);
    });
    request.once('timeout', () => request.destroy(new Error('Loopback timeout')));
    request.once('error', reject);
  });
}

function readInteraction(socket) {
  const expression = `(() => {
    if (!globalThis.__studioEnteredLibrary) {
      const enter = document.querySelector('button[data-enter-gallery="true"]');
      if (!enter) return false;
      globalThis.__studioEnteredLibrary = true;
      enter.click();
      return false;
    }
    const button = document.querySelector('button[data-category="external"]');
    if (!button) return false;
    const nav = document.querySelector('[aria-controls="library-navigation"]');
    if (!nav) return false;
    if (nav.getAttribute("aria-pressed") !== "true") { globalThis.__studioOpenedNav = true; nav.click(); return false; }
    if (!globalThis.__studioMeasureClicked) {
      globalThis.__studioMeasureClicked = true;
      button.click();
    }
    const ready = document.querySelector('h1')?.textContent === '外部资源库';
    if (ready && globalThis.__studioOpenedNav) nav.click();
    return ready;
  })()`;
  return new Promise((resolve, reject) => {
    let id = 0;
    let interval;
    const timer = setTimeout(() => finish(new Error('The installed UI did not react to category navigation')), 10000);
    function finish(error) {
      clearTimeout(timer);
      clearInterval(interval);
      socket.close();
      if (error) reject(error); else resolve();
    }
    const evaluate = () => socket.send(JSON.stringify({ id: ++id, method: 'Runtime.evaluate', params: { expression, returnByValue: true } }));
    socket.addEventListener('open', () => { evaluate(); interval = setInterval(evaluate, 30); }, { once: true });
    socket.addEventListener('error', () => finish(new Error('Unable to connect to the installed WebView')), { once: true });
    socket.addEventListener('message', (event) => {
      const response = JSON.parse(event.data);
      if (response.result?.result?.value === true) finish();
    });
  });
}

const measurements = [];
let idle;
for (let sample = 1; sample <= 10; sample++) {
  const port = await debuggerPort();
  const started = performance.now();
  const processHandle = spawn(exe, [], {
    env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-address=127.0.0.1 --remote-debugging-port=${port}` },
    stdio: 'ignore',
  });
  try {
    let target;
    const deadline = performance.now() + 15000;
    while (!target && performance.now() < deadline) {
      assert.equal(processHandle.exitCode, null, 'The newly launched process must own the measured window');
      const targets = await listTargets(port).catch(() => []);
      target = targets.find((page) => page.type === 'page' && /^https?:\/\/tauri\.localhost(?:\/|$)/.test(page.url));
      if (!target) await delay(25);
    }
    assert.ok(target?.webSocketDebuggerUrl, 'The installed app did not load its local page');
    await readInteraction(new WebSocket(target.webSocketDebuggerUrl));
    measurements.push(Math.round(performance.now() - started));
    console.log(`Start ${sample}: ${measurements.at(-1)} ms`);
    if (sample === 10) await delay(500);
  } finally {
    const args = ['-NoProfile', '-File', closer, '-StudioProcessId', String(processHandle.pid), '-Executable', exe];
    if (sample === 10) args.push('-Sample');
    if (processHandle.exitCode === null) {
      const result = await runPowerShell('pwsh.exe', args, { windowsHide: true, timeout: 25000 });
      if (sample === 10) idle = JSON.parse(result.stdout);
    }
  }
}

const sorted = measurements.toSorted((a, b) => a - b);
const report = {
  application: exe,
  samplesMs: measurements,
  medianMs: (sorted[4] + sorted[5]) / 2,
  p95Ms: sorted[Math.ceil(sorted.length * 0.95) - 1],
  method: 'New application process to a changed React heading after entering from welcome and clicking a sidebar category, including loopback CDP observation. No credentials or cloud assets loaded.',
  idle,
};
await writeFile(output, `${JSON.stringify(report, null, 2)}\n`);
console.log(JSON.stringify(report));
