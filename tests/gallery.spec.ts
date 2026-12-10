import { expect, test, type Locator, type Page } from "@playwright/test";

test("the app opens at the welcome screen, enters the gallery, and navigates categories", async ({ page }) => {
  const requests: string[] = [];
  page.on("request", (request) => requests.push(request.url()));
  await page.goto("/");
  await expect(page.getByRole("heading", { name: /Personal Design Studio/i })).toBeVisible();
  await page.locator('button[data-enter-gallery="true"]').click();
  await expect(page.getByRole("heading", { name: "全部素材", exact: true })).toBeVisible();
  await expect(page.getByText("未连接云端", { exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "暂无素材" })).toBeVisible();
  await page.getByRole("button", { name: "外部资源库", exact: true }).click();
  await expect(page.getByRole("heading", { name: "外部资源库", exact: true })).toBeVisible();
  expect(requests.every((url) => new URL(url).origin === new URL(page.url()).origin)).toBe(true);
});

const glass = {
  id: "glass",
  name: "玻璃材质",
  kind: "组件",
  status: "已验证",
  tags: ["材质"],
  technology: ["CSS"],
  rating: null,
  favorite: false,
  notionUrl: "https://www.notion.so/glass",
  originalUrl: null,
  license: "MIT",
  lastEdited: "2026-12-01T00:00:00Z",
  version: { path: "assets/glass-materials", commitSha: "a".repeat(40) },
  versionKey: "pinned-glass",
};

const mountains = {
  ...glass,
  id: "mountains",
  name: "像素山脉",
  kind: "动效",
  versionKey: "pinned-mountains",
  lastEdited: "2026-11-30T00:00:00Z",
};

const clouds = {
  ...glass,
  id: "clouds",
  name: "云朵",
  versionKey: "pinned-clouds",
  lastEdited: "2026-11-29T00:00:00Z",
};

async function mockDesktop(page: Page, scenario: "preview" | "cached" | "hover" | "slow-hover" | "startup") {
  await page.addInitScript(({ glass, mountains, clouds, scenario }) => {
    const snapshot = {
      items: scenario === "startup"
        ? [clouds, mountains, glass]
        : scenario === "hover" || scenario === "slow-hover" ? [glass, mountains] : [glass],
      syncedAt: "2026-12-01T00:00:00Z",
      authorized: false,
      assetsRepository: "studio/assets",
    };
    let refreshes = 0;
    const record = (key: string, value: string) => {
      const data = document.documentElement.dataset;
      data[key] = data[key] ? `${data[key]} ${value}` : value;
    };
    Object.assign(window, {
      isTauri: true,
      __TAURI_INTERNALS__: {
        metadata: { currentWindow: { label: "main" } },
        transformCallback: () => 1,
        async invoke(command: string, args: Record<string, unknown>) {
          if (command === "read_catalog") return snapshot;
          if (command === "load_catalog") {
            if (scenario === "cached" && refreshes++ === 0) {
              await new Promise((done) => setTimeout(done, 100));
              throw "connectionFailed";
            }
            return {
              ...snapshot,
              authorized: true,
              assetsRepository: scenario === "cached" ? "studio/current-assets" : snapshot.assetsRepository,
            };
          }
          if (command === "load_custom_names") return {};
          if (command === "load_cover") throw "invalidAsset";
          if (command === "read_asset_details") {
            return [
              { id: "clear", label: "Clear", description: "透明" },
              { id: "frosted", label: "Frosted", description: "乳白磨砂" },
            ];
          }
          if (command === "prepare_preview") {
            const asset = snapshot.items.find((item) => item.id === args.id && item.versionKey === args.versionKey);
            if (!asset) throw "missingVersion";
            record("preparedPreviews", asset.id);
            return "ready";
          }
          if (command === "open_preview") {
            const asset = snapshot.items.find((item) => item.id === args.id && item.versionKey === args.versionKey);
            if (!asset) throw "missingVersion";
            const variant = args.variantId ?? (asset.id === glass.id ? "default" : asset.id);
            record("openedPreviews", String(variant));
            if (variant === "clear") await new Promise((done) => setTimeout(done, 180));
            if (scenario === "slow-hover") await new Promise((done) => setTimeout(done, 800));
            return { url: `/preview-fixture/${variant}`, session: String(variant) };
          }
          if (command === "read_variant_snippet") {
            if (args.versionKey !== glass.versionKey) throw "missingVersion";
            const variant = args.variantId;
            if (variant === "clear") await new Promise((done) => setTimeout(done, 260));
            return `<div data-material="${variant}">sample</div>`;
          }
          if (command === "close_preview") {
            record("closedPreviews", String(args.session));
            return;
          }
          if (command.endsWith("|listen")) return 1;
          return false;
        },
      },
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
    });
  }, { glass, mountains, clouds, scenario });
  await page.route("**/preview-fixture/*", (route) => {
    const variant = new URL(route.request().url()).pathname.split("/").at(-1);
    if (variant === mountains.id) {
      return route.fulfill({
        contentType: "text/html; charset=utf-8",
        body: `<button id="scene" style="margin-top:48px">暂停</button><output>0</output><script>
          let frame = 0;
          const animation = setInterval(() => { document.querySelector("output").textContent = ++frame }, 32);
          document.querySelector("#scene").onclick = (event) => {
            clearInterval(animation);
            event.target.textContent = "已暂停";
          };
        </script>`,
      });
    }
    return route.fulfill({
      contentType: "text/html; charset=utf-8",
      body: `<button id="scene" style="margin-top:48px">浅色背景</button><script>
        document.querySelector("#scene").onclick = (event) => {
          event.target.textContent = "深色背景";
          document.body.dataset.variant = "${variant}";
        };
      </script>`,
    });
  });
  await page.goto("/");
  if (scenario !== "startup") await page.locator('button[data-enter-gallery="true"]').click();
}

async function centerOf(locator: Locator) {
  const box = await locator.boundingBox();
  if (!box) throw new Error("Expected a visible hover target");
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

test("the authorized catalog prepares the first two cards while the welcome screen is open", async ({ page }) => {
  await mockDesktop(page, "startup");
  const root = page.locator("html");
  await expect(page.getByRole("heading", { name: /Personal Design Studio/i })).toBeVisible();
  await expect(root).toHaveAttribute("data-prepared-previews", "glass mountains");
  await expect(root).not.toHaveAttribute("data-opened-previews");

  await page.locator('button[data-enter-gallery="true"]').click();
  const thirdCard = page.locator("article.asset-card", { hasText: clouds.name });
  await thirdCard.hover();
  await expect(root).toHaveAttribute("data-prepared-previews", /\bclouds\b/);
  await expect(thirdCard.locator("iframe")).toHaveAttribute("src", "/preview-fixture/clouds");
});

test("hover plays only the card under the mouse and click makes that frame interactive", async ({ page }) => {
  await mockDesktop(page, "hover");
  const firstCard = page.locator("article.asset-card", { hasText: glass.name });
  const secondCard = page.locator("article.asset-card", { hasText: mountains.name });
  const root = page.locator("html");
  const search = page.getByRole("searchbox", { name: "搜索素材" });
  await expect(secondCard).toBeVisible();
  const first = await centerOf(firstCard.locator(".asset-card-media"));
  const second = await centerOf(secondCard.locator(".asset-card-media"));
  const outside = await centerOf(search);
  await page.mouse.move(first.x, first.y);
  await page.mouse.move(second.x, second.y);
  await page.mouse.move(outside.x, outside.y);
  await page.waitForTimeout(1200);
  await expect(root).not.toHaveAttribute("data-opened-previews");
  await expect(page.locator("iframe")).toHaveCount(0);

  await page.mouse.move(second.x, second.y);
  await expect(root).toHaveAttribute("data-prepared-previews", /\bmountains\b/);
  await expect(secondCard.locator("iframe")).toHaveCount(0);
  await expect(firstCard).toHaveClass(/is-selected/);
  const frame = secondCard.locator("iframe");
  const scene = frame.contentFrame();
  await expect(frame).toHaveAttribute("src", "/preview-fixture/mountains");
  await expect(frame).toHaveAttribute("tabindex", "-1");
  await expect(frame).toHaveCSS("pointer-events", "none");
  await expect(scene.locator("output")).toHaveText(/[1-9]/);
  await expect(firstCard).toHaveClass(/is-selected/);
  await expect(page.locator("iframe")).toHaveCount(1);

  await page.mouse.move(outside.x, outside.y);
  await expect(frame).toHaveCount(0);
  await expect(root).toHaveAttribute("data-closed-previews", "mountains");

  await page.mouse.move(second.x, second.y);
  await expect(frame).toBeVisible();
  await secondCard.getByRole("button", { name: "试用" }).click();
  await expect(secondCard).toHaveClass(/is-selected/);
  await expect(frame).toHaveCSS("pointer-events", "auto");
  await scene.getByRole("button", { name: "暂停" }).click();
  await expect(scene.getByRole("button", { name: "已暂停" })).toBeVisible();
  await page.mouse.move(first.x, first.y);
  await page.waitForTimeout(1200);
  await expect(root).toHaveAttribute("data-opened-previews", "mountains mountains");
  await expect(scene.getByRole("button", { name: "已暂停" })).toBeVisible();
});

test("filtering cancels a hover while its preview is opening", async ({ page }) => {
  await mockDesktop(page, "slow-hover");
  const secondCard = page.locator("article.asset-card", { hasText: mountains.name });
  const root = page.locator("html");
  await secondCard.hover();
  await expect(root).toHaveAttribute("data-opened-previews", "mountains");
  await page.getByRole("searchbox", { name: "搜索素材" }).fill(glass.name);
  await expect(secondCard).toHaveCount(0);
  await expect(root).toHaveAttribute("data-closed-previews", "mountains");
  await expect(page.locator("iframe")).toHaveCount(0);
});

test("reduced motion keeps the cover visible and still allows keyboard preview", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await mockDesktop(page, "hover");
  const secondCard = page.locator("article.asset-card", { hasText: mountains.name });
  await secondCard.hover();
  await page.waitForTimeout(1200);
  await expect(page.locator("iframe")).toHaveCount(0);
  await expect(page.locator("html")).not.toHaveAttribute("data-prepared-previews");
  await secondCard.getByRole("button", { name: "试用" }).press("Enter");
  await expect(secondCard.locator("iframe")).toHaveAttribute("src", "/preview-fixture/mountains");
});

test("opens one interactive card, takes the latest style, and copies that style only", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await mockDesktop(page, "preview");
  const card = page.locator("article.asset-card", { hasText: "玻璃材质" });
  await card.getByRole("button", { name: "试用" }).click();
  const cardFrame = card.frameLocator("iframe");
  await cardFrame.getByRole("button", { name: "浅色背景" }).click();
  await expect(cardFrame.getByRole("button", { name: "深色背景" })).toBeVisible();
  const workbench = page.getByRole("complementary", { name: "素材预览" });
  await workbench.getByRole("button", { name: "预览", exact: true }).click();
  await expect(card.locator("iframe")).toHaveCount(0);
  await expect(workbench.locator("iframe")).toHaveCount(1);
  await workbench.getByRole("button", { name: "Clear", exact: true }).click();
  await workbench.getByRole("button", { name: "Frosted", exact: true }).click();
  await expect(workbench.locator("iframe")).toHaveAttribute("src", "/preview-fixture/frosted");
  const workbenchFrame = workbench.frameLocator("iframe");
  await workbenchFrame.getByRole("button", { name: "浅色背景" }).click();
  await workbench.getByRole("button", { name: "全屏", exact: true }).click();
  await expect(page.getByRole("dialog", { name: "玻璃材质 全屏" })).toBeVisible();
  await expect(workbenchFrame.getByRole("button", { name: "深色背景" })).toBeVisible();
  await workbench.getByRole("button", { name: "退出全屏", exact: true }).click();
  await expect(workbenchFrame.getByRole("button", { name: "深色背景" })).toBeVisible();
  await workbench.getByRole("button", { name: "复制此样式" }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText()))
    .toBe('<div data-material="frosted">sample</div>');
  await expect(workbench.getByRole("button", { name: "已复制" })).toBeVisible();
  await expect(page.locator("iframe")).toHaveCount(1);
  await page.getByRole("banner").getByRole("button", { name: "欢迎页" }).click();
  await expect(page.locator("iframe")).toHaveCount(0);
  await expect(page.locator("html")).toHaveAttribute("data-closed-previews", /\bfrosted\b/);
});

test("recovers the cached catalog and copies from the repository returned by the retry", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await mockDesktop(page, "cached");
  const card = page.locator("article.asset-card", { hasText: "玻璃材质" });
  await expect(page.getByText("无法连接 Notion", { exact: true })).toBeVisible();
  await expect(page.getByText(/上次同步/)).toBeVisible();
  await expect(card).toBeVisible();
  await expect(card.getByRole("button", { name: "试用" })).toHaveCount(0);
  await page.getByRole("button", { name: "重试连接" }).click();
  await expect(card).toBeVisible();
  await expect(card.getByRole("button", { name: "试用" })).toBeVisible();
  await page.getByRole("complementary", { name: "素材预览" })
    .getByRole("button", { name: "复制指令", exact: true }).first().click();
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toContain("仓库：studio/current-assets");
});
