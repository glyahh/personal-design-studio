import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { access } from "node:fs/promises";
import { createServer as createHttpServer, get } from "node:http";
import { createServer } from "node:net";
import { setTimeout } from "node:timers/promises";
import { remote } from "webdriverio";

const [appPath, nativeDriverPath, screenshotPath] = process.argv.slice(2);
if (!appPath || !nativeDriverPath) {
  throw new Error("Pass the production application EXE and msedgedriver.exe paths.");
}

await Promise.all([access(appPath), access(nativeDriverPath)]);
process.env.NO_PROXY = [process.env.NO_PROXY, "127.0.0.1", "localhost"].filter(Boolean).join(",");

async function reservePort() {
  const server = createServer();
  await new Promise((ready, reject) => {
    server.once("error", reject).listen(0, "127.0.0.1", ready);
  });
  const { port } = server.address();
  await new Promise((done) => server.close(done));
  return port;
}

function localEndpoint(url) {
  return new Promise((resolve, reject) => {
    const request = get(url, { agent: false, timeout: 900 }, (response) => {
      let body = "";
      response.setEncoding("utf8").on("data", (chunk) => { body += chunk; });
      response.once("end", () => resolve({ status: response.statusCode, body }));
      response.once("error", reject);
    });
    request.once("timeout", () => request.destroy(new Error("loopback probe timed out")));
    request.once("error", reject);
  });
}

async function waitForEndpoint(process, url, label, predicate) {
  let startupError;
  let lastProbe = "connection unavailable";
  process.once("error", (error) => (startupError = error));
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    if (startupError) throw new Error(`${label} could not start`, { cause: startupError });
    if (process.exitCode !== null) throw new Error(`${label} exited with code ${process.exitCode}`);
    const response = await localEndpoint(url).catch(() => null);
    if (response) {
      lastProbe = `HTTP ${response.status}`;
      if (response.status === 200 && predicate(response.body)) return;
    }
    await setTimeout(200);
  }
  throw new Error(`${label} did not expose its expected loopback endpoint over ${url} (${lastProbe}, process ${process.pid})`);
}

async function assertUnlistedFrameIsBlocked(browser) {
  let received = 0;
  const probe = createHttpServer((request, response) => {
    received += 1;
    response.writeHead(200, { "Content-Type": "text/plain" }).end("Unlisted preview fixture");
  });
  await new Promise((resolve, reject) => probe.once("error", reject).listen(0, "127.0.0.1", resolve));
  try {
    const address = `http://127.0.0.1:${probe.address().port}/unlisted-preview`;
    await browser.execute((url) => new Promise((resolve) => {
      const frame = document.createElement("iframe");
      frame.hidden = true;
      frame.setAttribute("sandbox", "allow-scripts");
      const cleanup = () => {
        clearTimeout(timeout);
        frame.remove();
        resolve();
      };
      const timeout = setTimeout(cleanup, 2000);
      frame.addEventListener("load", cleanup, { once: true });
      frame.src = url;
      document.body.append(frame);
    }), address);
    assert.equal(received, 0, "The installed WebView requested an unlisted preview origin");
  } finally {
    await new Promise((resolve) => {
      probe.close(resolve);
      probe.closeAllConnections();
    });
  }
}

async function checkLaunch(collapseBeforeExit) {
  const debuggerAddress = `127.0.0.1:${await reservePort()}`;
  const studioPage = /^https?:\/\/tauri\.localhost(?:\/|$)/;
  const bridgePort = await reservePort();
  const nativePort = await reservePort();
  const application = spawn(appPath, [], {
    env: {
      ...process.env,
      TAURI_WEBVIEW_AUTOMATION: "true",
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-address=127.0.0.1 --remote-debugging-port=${debuggerAddress.split(":")[1]}`,
    },
    stdio: "inherit",
  });
  let bridge;
  let session;
  try {
    await waitForEndpoint(application, `http://${debuggerAddress}/json/list`, "Installed WebView2 app", (body) => {
      const targets = JSON.parse(body);
      return targets.some((target) => target.type === "page" && studioPage.test(target.url));
    });
    bridge = spawn("tauri-driver", ["--port", String(bridgePort), "--native-port", String(nativePort), "--native-driver", nativeDriverPath], { stdio: "inherit" });
    await waitForEndpoint(bridge, `http://127.0.0.1:${nativePort}/status`, "Native Edge WebDriver", () => true);
    await waitForEndpoint(bridge, `http://127.0.0.1:${bridgePort}/status`, "tauri-driver", () => true);
    session = await remote({
      hostname: "127.0.0.1",
      port: bridgePort,
      path: "/",
      logLevel: "error",
      connectionRetryTimeout: 20_000,
      connectionRetryCount: 0,
      capabilities: {
        browserName: "webview2",
        "ms:edgeOptions": { debuggerAddress },
        "wdio:enforceWebDriverClassic": true,
      },
    });
    const windowHandles = await session.getWindowHandles();
    const visited = [];
    let foundStudio = false;
    for (const handle of windowHandles) {
      await session.switchToWindow(handle);
      const url = await session.getUrl();
      visited.push(url === "about:blank" ? url : new URL(url).origin);
      if (studioPage.test(url)) {
        foundStudio = true;
        break;
      }
    }
    assert.ok(foundStudio, `Edge WebDriver did not attach to the Studio page (${visited.join(", ")})`);
    const welcome = await session.$(".studio-home h1");
    await welcome.waitForDisplayed();
    assert.equal((await welcome.getText()).replace(/\s+/g, " "), "Personal Design Studio");
    await (await session.$('button[data-enter-gallery="true"]')).click();
    const heading = await session.$(".studio-gallery h1");
    await heading.waitForDisplayed();
    assert.equal(await heading.getText(), "组件库");
    const navigation = await session.$('[aria-controls="library-navigation"]');
    assert.equal(await navigation.getAttribute("aria-pressed"), "true", "Sidebar must start pinned");
    assert.equal(await navigation.getAttribute("aria-expanded"), "true", "Sidebar must start open");
    if (process.env.STUDIO_EXPECT_CONNECTION_STATUS) {
      const status = await session.$('[role="status"]');
      await session.waitUntil(async () => (await status.getText()) === process.env.STUDIO_EXPECT_CONNECTION_STATUS);
    }
    if (collapseBeforeExit) {
      await navigation.click();
      await session.waitUntil(async () => (await navigation.getAttribute("aria-pressed")) === "false");
      await (await session.$('button[aria-label="分类"]')).waitForDisplayed();
      return;
    }
    if (screenshotPath) await session.saveScreenshot(screenshotPath);
    assert.equal(await (await session.$('button[data-category="external"]')).isDisplayed(), true);
    await (await session.$('button[data-category="external"]')).click();
    assert.equal(await heading.getText(), "外部资源库");
    await assertUnlistedFrameIsBlocked(session);
  } finally {
    try {
      await session?.deleteSession();
    } finally {
      bridge?.kill();
      if (application.exitCode === null && application.signalCode === null) {
        await new Promise((resolve) => {
          application.once("exit", resolve);
          if (!application.kill()) resolve();
        });
      }
    }
  }
}

await checkLaunch(true);
await checkLaunch(false);
