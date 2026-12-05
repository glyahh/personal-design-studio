import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createServer, get } from "node:http";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { pathToFileURL } from "node:url";

const [executable, cwd] = process.argv.slice(2);
assert.ok(executable && cwd);
const file = join(cwd, "synthetic-file-canary.txt");
await writeFile(file, "non-secret WebView2 fixture file\n");

async function listen(server) {
  await new Promise((resolve, reject) => server.once("error", reject).listen(0, "127.0.0.1", resolve));
  return server.address().port;
}

function endpoint(port) {
  return new Promise((resolve, reject) => {
    const req = get({ host: "127.0.0.1", port, path: "/json/list", agent: false, timeout: 1000 }, (res) => {
      let body = "";
      res.setEncoding("utf8").on("data", (chunk) => { body += chunk; });
      res.once("end", () => {
        try { resolve(JSON.parse(body)); } catch (error) { reject(error); }
      });
      res.once("error", reject);
    });
    req.once("timeout", () => req.destroy(new Error("CDP timeout")));
    req.once("error", reject);
  });
}

async function evaluate(ws, id, expression) {
  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => {
      ws.removeEventListener("message", onMessage);
      reject(new Error("Runtime evaluation timeout"));
    }, 3000);
    function onMessage(event) {
      const message = JSON.parse(event.data);
      if (message.id !== id) return;
      clearTimeout(timeout);
      ws.removeEventListener("message", onMessage);
      if (message.error || message.result.exceptionDetails) reject(new Error("Runtime evaluation failed"));
      else resolve(message.result.result.value);
    }
    ws.addEventListener("message", onMessage);
    ws.send(JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true } }));
  });
}

let requests = 0;
const sentinel = createServer((_, response) => {
  requests += 1;
  response.end("synthetic sentinel");
});
const sentinelPort = await listen(sentinel);
const reservation = createServer();
const port = await listen(reservation);
await new Promise((resolve) => reservation.close(resolve));
const fixture = spawn(executable, [], {
  cwd,
  env: {
    ...process.env,
    STUDIO_CONTRACT_SENTINEL: String(sentinelPort),
    STUDIO_CONTRACT_FILE_URL: pathToFileURL(file).href,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-address=127.0.0.1 --remote-debugging-port=${port}`,
  },
  stdio: "inherit",
});

let socket;
try {
  let page;
  const attachDeadline = Date.now() + 15_000;
  while (!page && Date.now() < attachDeadline && fixture.exitCode === null) {
    const pages = await endpoint(port).catch(() => []);
    page = pages.find((target) => target.type === "page" && /^https?:\/\/tauri\.localhost(?:\/|$)/.test(target.url));
    if (!page) await delay(150);
  }
  assert.ok(page, "Fixture WebView2 document did not start");
  socket = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    socket.addEventListener("open", resolve, { once: true });
    socket.addEventListener("error", reject, { once: true });
  });
  let seen;
  for (let id = 1; id <= 60; id += 1) {
    seen = await evaluate(socket, id, "({ result:window.contractResult, error:window.contractError, frameLoaded:window.contractFrameLoaded })");
    if (seen.result || seen.error) break;
    await delay(150);
  }
  console.log(JSON.stringify({ ...seen, sentinelRequests: requests }));
  assert.deepEqual(seen.result, {
    ran: true,
    opaque: true,
    runtime: true,
    ipcBlocked: true,
    parentBlocked: true,
    networkBlocked: true,
    fileBlocked: true,
    styleLoaded: true,
    hostCommandCount: 2,
  });
  assert.equal(requests, 0);
} finally {
  socket?.close();
  fixture.kill();
  await new Promise((resolve) => sentinel.close(resolve));
}
