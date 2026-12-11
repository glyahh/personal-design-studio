import { expect, test, type Locator, type Page } from "@playwright/test";

async function enterLibrary(page: Page) {
  await expect(page.getByRole("heading", { name: /Personal Design Studio/i })).toBeVisible();
  await page.locator('button[data-enter-gallery="true"]').click();
  await expect(page.getByRole("heading", { name: "组件库" })).toBeVisible();
}

test("the app starts on welcome and enters the library with navigation pinned", async ({ page }) => {
  const requests: string[] = [];
  page.on("request", (request) => requests.push(request.url()));
  await page.goto("/");
  const sidebar = page.locator('[aria-controls="library-navigation"]');
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(247, 246, 242)");
  await expect(page.locator(".studio-home h1")).toHaveCSS("color", "rgb(23, 22, 21)");
  await expect(page.getByRole("button", { name: "进入", exact: true })).toHaveCSS(
    "background-color", "rgb(184, 86, 72)",
  );
  await expect(sidebar).toHaveAttribute("aria-expanded", "false");
  await expect(sidebar).toHaveAttribute("aria-pressed", "false");
  await expect(page.locator("#library-navigation")).toHaveCount(0);
  await expect(page.getByRole("navigation", { name: "分类入口" }).getByRole("button")).toHaveCount(8);
  await enterLibrary(page);
  await expect(sidebar).toHaveAttribute("aria-expanded", "true");
  await expect(sidebar).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByText("未连接云端", { exact: true })).toBeVisible();
  await expect(page.getByRole("heading", { name: "暂无素材" })).toBeVisible();
  await page.getByRole("button", { name: "外部资源库", exact: true }).click();
  await expect(page.getByRole("heading", { name: "外部资源库", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "欢迎页" }).click();
  await expect(page.getByRole("heading", { name: /Personal Design Studio/i })).toBeVisible();
  expect(requests.every((url) => new URL(url).origin === new URL(page.url()).origin)).toBe(true);
});

test("fresh launch ignores a legacy collapsed preference and never saves the new choice", async ({ page }) => {
  await page.addInitScript(() => {
    if (!sessionStorage.getItem("seeded")) {
      localStorage.setItem("studio.pinned", "false");
      sessionStorage.setItem("seeded", "true");
    }
  });
  await page.goto("/");
  await enterLibrary(page);
  const pin = page.locator('[aria-controls="library-navigation"]');
  await expect(pin).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByRole("navigation", { name: "素材分类" })).toBeVisible();
  await pin.click();
  await expect(page.getByRole("button", { name: "分类", exact: true })).toBeVisible();
  await pin.click();
  await expect(pin).toHaveAttribute("aria-pressed", "true");
  expect(await page.evaluate(() => localStorage.getItem("studio.pinned"))).toBe("false");
  await pin.click();
  await page.reload();
  await enterLibrary(page);
  await expect(pin).toHaveAttribute("aria-expanded", "true");
  await expect(page.getByRole("button", { name: "分类", exact: true })).toBeHidden();
});

test("direct Agent and library routes bypass welcome", async ({ page }) => {
  await page.goto("/#/agent");
  await expect(page.getByRole("heading", { name: "Agent" })).toBeVisible();
  await expect(page.locator("#library-navigation")).toHaveCount(0);
  await page.goto("/#/library");
  await expect(page.getByRole("heading", { name: "组件库" })).toBeVisible();
  await page.reload();
  await expect(page.getByRole("navigation", { name: "素材分类" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "组件库" })).toBeVisible();
});

const glass = {
  id: "glass",
  name: "玻璃材质",
  kind: "组件",
  status: "已验证",
  tags: ["材质", "半透明"],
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
  tags: ["像素风"],
  versionKey: "pinned-mountains",
  lastEdited: "2026-11-30T00:00:00Z",
};

const clouds = {
  ...glass,
  id: "clouds",
  name: "云朵",
  tags: ["天空"],
  versionKey: "pinned-clouds",
  lastEdited: "2026-11-29T00:00:00Z",
};

async function mockDesktop(
  page: Page,
  scenario: "preview" | "cached" | "hover" | "slow-hover" | "startup",
  route: "/" | "/#/library" = "/",
) {
  await page.addInitScript(
    ({ glass, mountains, clouds, scenario }) => {
      const snapshot = {
        items:
          scenario === "startup"
            ? [clouds, mountains, glass]
            : scenario === "hover" || scenario === "slow-hover"
              ? [glass, mountains]
              : [glass],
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
                assetsRepository:
                  scenario === "cached" ? "studio/current-assets" : snapshot.assetsRepository,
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
              const asset = snapshot.items.find(
                (item) => item.id === args.id && item.versionKey === args.versionKey,
              );
              if (!asset) throw "missingVersion";
              record("preparedPreviews", asset.id);
              return "ready";
            }
            if (command === "open_preview") {
              const asset = snapshot.items.find(
                (item) => item.id === args.id && item.versionKey === args.versionKey,
              );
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
    },
    { glass, mountains, clouds, scenario },
  );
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
  await page.goto(route);
  if (route === "/") {
    await expect(page.getByRole("heading", { name: /Personal Design Studio/i })).toBeVisible();
  }
}

test("tagged assets never add secondary navigation buttons", async ({ page }) => {
  await mockDesktop(page, "startup", "/#/library");
  const sidebar = page.locator("#library-navigation");
  const pin = page.locator('[aria-controls="library-navigation"]');
  if (await pin.getAttribute("aria-pressed") === "false") await pin.click();
  await expect(page.locator("article.asset-card")).toHaveCount(3);
  await expect(sidebar.getByRole("button")).toHaveCount(8);
});

async function centerOf(locator: Locator) {
  const box = await locator.boundingBox();
  if (!box) throw new Error("Expected a visible hover target");
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}

test("welcome search matches tags and category entry clears old searches and trash", async ({ page }) => {
  await mockDesktop(page, "hover");
  const allCount = page.locator('[data-home-category="all"] .studio-home-tile-count');
  const search = page.getByRole("searchbox", { name: "搜索素材" });
  await expect(allCount).toHaveText("2");
  await search.fill(" 半透明 ");
  await search.press("Enter");
  const sidebar = page.locator("#library-navigation");
  await expect(sidebar.getByRole("button")).toHaveCount(8);
  await expect(sidebar.locator(".studio-nav-label")).toHaveText([
    "全部素材", "动效", "组件", "页面", "设计系统", "视觉特效", "收藏", "外部资源库",
  ]);
  await expect(sidebar.locator('[data-category="all"] .studio-nav-count')).toHaveText("2");
  await expect(search).toHaveValue("半透明");
  const cards = page.locator("article.asset-card");
  await expect(cards).toHaveCount(1);
  await expect(cards).toContainText("玻璃材质");
  await page.getByRole("button", { name: "欢迎页" }).click();
  await page.locator('[data-home-category="motion"]').click();
  await expect(page.getByRole("heading", { name: "动效", exact: true })).toBeVisible();
  await expect(cards).toHaveCount(1);
  await expect(cards).toContainText("像素山脉");
  await page.getByRole("button", { name: "废纸篓", exact: true }).click();
  await expect(page.getByRole("heading", { name: "废纸篓" })).toBeVisible();
  await page.getByRole("button", { name: "欢迎页" }).click();
  await expect(allCount).toHaveText("2");
  await page.keyboard.press("Control+k");
  await expect(page.getByRole("heading", { name: "组件库" })).toBeVisible();
  await expect(search).toBeFocused();
  await expect(search).toHaveValue("");
  await expect(cards).toHaveCount(2);
});

test("the authorized catalog prepares only the first two cards on launch", async ({ page }) => {
  await mockDesktop(page, "startup");
  const root = page.locator("html");
  await expect(root).toHaveAttribute("data-prepared-previews", "glass mountains");
  await expect(root).not.toHaveAttribute("data-opened-previews");
  await enterLibrary(page);
  await expect(root).toHaveAttribute("data-prepared-previews", "glass mountains");
  await expect(root).not.toHaveAttribute("data-opened-previews");

  const thirdCard = page.locator("article.asset-card", { hasText: clouds.name });
  await thirdCard.hover();
  await expect(root).toHaveAttribute("data-prepared-previews", /\bclouds\b/);
  await expect(thirdCard.locator("iframe")).toHaveAttribute("src", "/preview-fixture/clouds");
});

test("hover plays only the card under the mouse and click makes that frame interactive", async ({
  page,
}) => {
  await mockDesktop(page, "hover");
  await enterLibrary(page);
  const firstCard = page.locator("article.asset-card", { hasText: glass.name });
  const secondCard = page.locator("article.asset-card", { hasText: mountains.name });
  const root = page.locator("html");
  await page.keyboard.press("Control+k");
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
  await enterLibrary(page);
  const secondCard = page.locator("article.asset-card", { hasText: mountains.name });
  const root = page.locator("html");
  await secondCard.hover();
  await expect(root).toHaveAttribute("data-opened-previews", "mountains");
  await page.keyboard.press("Control+k");
  await page.getByRole("searchbox", { name: "搜索素材" }).fill(glass.name);
  await expect(secondCard).toHaveCount(0);
  await expect(root).toHaveAttribute("data-closed-previews", "mountains");
  await expect(page.locator("iframe")).toHaveCount(0);
});

test("reduced motion keeps the cover visible and still allows keyboard preview", async ({
  page,
}) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await mockDesktop(page, "hover");
  await enterLibrary(page);
  const secondCard = page.locator("article.asset-card", { hasText: mountains.name });
  await secondCard.hover();
  await page.waitForTimeout(1200);
  await expect(page.locator("iframe")).toHaveCount(0);
  await expect(page.locator("html")).not.toHaveAttribute("data-prepared-previews");
  await secondCard.getByRole("button", { name: "试用" }).press("Enter");
  await expect(secondCard.locator("iframe")).toHaveAttribute("src", "/preview-fixture/mountains");
});

test("hovering a collection style switches preview and copy together", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await mockDesktop(page, "preview");
  await enterLibrary(page);
  await page.locator(".asset-card-media").first().click();
  const modal = page.getByRole("dialog", { name: "组件详情" });
  const clear = modal.getByRole("button", { name: "Clear", exact: true });
  const frosted = modal.getByRole("button", { name: "Frosted", exact: true });
  await clear.hover();
  await frosted.hover();
  await expect(modal.locator("iframe")).toHaveAttribute("src", "/preview-fixture/frosted");
  await expect(frosted).toHaveAttribute("aria-pressed", "true");
  await modal.getByRole("button", { name: "复制此样式" }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
    '<div data-material="frosted">sample</div>',
  );
  await page.emulateMedia({ reducedMotion: "reduce" });
  await clear.hover();
  await page.waitForTimeout(500);
  await expect(frosted).toHaveAttribute("aria-pressed", "true");
  await clear.press("Enter");
  await expect(modal.locator("iframe")).toHaveAttribute("src", "/preview-fixture/clear");
  await modal.getByRole("button", { name: "复制此样式" }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
    '<div data-material="clear">sample</div>',
  );
});

test("opens one interactive card, takes the latest style, and copies that style only", async ({
  page,
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await mockDesktop(page, "preview");
  await enterLibrary(page);
  const card = page.locator("article.asset-card", { hasText: "玻璃材质" });
  await card.getByRole("button", { name: "试用" }).click();
  const cardFrame = card.frameLocator("iframe");
  await cardFrame.getByRole("button", { name: "浅色背景" }).click();
  await expect(cardFrame.getByRole("button", { name: "深色背景" })).toBeVisible();
  await page.getByRole("button", { name: "展开预览" }).click();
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
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
    '<div data-material="frosted">sample</div>',
  );
  await expect(workbench.getByRole("button", { name: "已复制" })).toBeVisible();
  await expect(page.locator("iframe")).toHaveCount(1);
  await page.getByRole("banner").getByRole("button", { name: "欢迎页" }).click();
  await expect(page.locator("iframe")).toHaveCount(0);
  await expect(page.locator("html")).toHaveAttribute("data-closed-previews", /\bfrosted\b/);
});

test("recovers the cached catalog and copies from the repository returned by the retry", async ({
  page,
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await mockDesktop(page, "cached");
  await enterLibrary(page);
  const card = page.locator("article.asset-card", { hasText: "玻璃材质" });
  await expect(page.getByText("无法连接 Notion", { exact: true })).toBeVisible();
  await expect(page.getByText(/上次同步/)).toBeVisible();
  await expect(card).toBeVisible();
  await expect(card.getByRole("button", { name: "试用" })).toHaveCount(0);
  await page.getByRole("button", { name: "重试连接" }).click();
  await expect(card).toBeVisible();
  await expect(card.getByRole("button", { name: "试用" })).toBeVisible();
  await page.getByRole("button", { name: "展开预览" }).click();
  await page
    .getByRole("complementary", { name: "素材预览" })
    .getByRole("button", { name: "复制指令", exact: true })
    .first()
    .click();
  await expect
    .poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toContain("仓库：studio/current-assets");
});
test("sidebar collapse lasts only for this session and peek never shifts the grid", async ({ page }) => {
  await page.goto("/");
  const nav = page.locator("#library-navigation");
  const pin = page.locator('[aria-controls="library-navigation"]');
  const grid = page.locator(".studio-gallery");
  await pin.click();
  await expect(page.getByRole("navigation", { name: "素材分类" })).toBeVisible();
  await expect(pin).toHaveAttribute("aria-pressed", "true");
  await pin.click();
  await expect(pin).toHaveAttribute("aria-pressed", "false");
  await page.getByRole("button", { name: "欢迎页" }).click();
  await enterLibrary(page);
  await expect(nav).toHaveAttribute("inert", "");
  await expect(pin).toHaveAttribute("aria-pressed", "false");
  const initial = await grid.boundingBox();
  await page.mouse.move(1, 130);
  await page.mouse.move(450, 135);
  await page.waitForTimeout(230);
  await expect(pin).toHaveAttribute("aria-expanded", "false");
  await page.mouse.move(1, 130);
  await expect(pin).toHaveAttribute("aria-expanded", "true");
  await expect(nav).not.toHaveAttribute("inert", "");
  expect(await grid.boundingBox()).toEqual(initial);
  await page.mouse.move(475, 137);
  await expect(pin).toHaveAttribute("aria-expanded", "false");
  await pin.click();
  await expect(pin).toHaveAttribute("aria-pressed", "true");
  await page.reload();
  await enterLibrary(page);
  await expect(pin).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: "Agent", exact: true }).click();
  await expect(nav).toHaveCount(0);
  await expect(page.getByRole("heading", { name: "Agent" })).toBeVisible();
  await page.getByRole("button", { name: "组件库", exact: true }).click();
  await expect(pin).toHaveAttribute("aria-pressed", "true");
  await pin.click();
  await page.getByRole("button", { name: "Agent", exact: true }).click();
  await page.getByRole("button", { name: "组件库", exact: true }).click();
  await expect(pin).toHaveAttribute("aria-pressed", "false");
  await page.reload();
  await expect(page.getByRole("heading", { name: "组件库" })).toBeVisible();
  await expect(pin).toHaveAttribute("aria-pressed", "true");
  await page.getByRole("button", { name: "欢迎页" }).click();
  await expect(page.getByRole("heading", { name: /Personal Design Studio/i })).toBeVisible();
  await pin.click();
  await expect(page.getByRole("navigation", { name: "素材分类" })).toBeVisible();
  await expect(pin).toHaveAttribute("aria-pressed", "true");
});
test("search never dismisses a collection draft and an unconfirmed style never replaces an Agent draft", async ({
  page,
}) => {
  await page.addInitScript(
    ({ glass }) => {
      const draft = JSON.stringify({
        name: "旧稿",
        mode: "new",
        brief: "保留这个意图",
        versions: [],
      });
      const settings = new Map([["draft", draft]]);
      Object.assign(window, {
        isTauri: true,
        __TAURI_INTERNALS__: {
          metadata: { currentWindow: { label: "main" } },
          transformCallback: () => 1,
          async invoke(command: string, args: Record<string, string>) {
            if (command === "read_library")
              return {
                items: [{ ...glass, revision: "local-1" }],
                migrationDone: true,
                pinned: false,
                syncMode: "off",
              };
            if (command === "read_setting") return settings.get(args.key) ?? null;
            if (command === "save_setting") {
              settings.set(args.key, args.value);
              return;
            }
            if (command === "load_custom_names") return {};
            if (command === "read_asset_details")
              return [{ id: "clear", label: "Clear", description: "透明" }];
            if (command.endsWith("|listen")) return 1;
            return false;
          },
        },
        __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
      });
    },
    { glass },
  );
  await page.goto("/");
  await enterLibrary(page);
  await expect(page.getByRole("navigation", { name: "素材分类" })).toBeVisible();
  await page.getByRole("button", { name: "收集素材" }).click();
  await page.getByRole("button", { name: "代码", exact: true }).click();
  const field = page.getByRole("textbox", { name: "HTML 源码" });
  await field.fill("<p>保留</p>");
  await page.keyboard.press("Control+k");
  await expect(field).toHaveValue("<p>保留</p>");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "更多操作" }).click();
  await page.getByRole("menuitem", { name: "微调组件" }).click();
  await page.getByRole("dialog", { name: "选择组件" }).waitFor();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("textbox", { name: "制作要求" })).toHaveValue("保留这个意图");
  await page.getByRole("button", { name: "组件库", exact: true }).click();
  await page.getByRole("button", { name: "Agent", exact: true }).click();
  await expect(page.getByRole("textbox", { name: "制作要求" })).toHaveValue("保留这个意图");
});
test("collection rejects missing files and copying embeds CSS assets relative to the sheet", async ({
  page,
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.addInitScript(
    ({ glass }) => {
      Object.assign(window, {
        isTauri: true,
        __TAURI_INTERNALS__: {
          metadata: { currentWindow: { label: "main" } },
          transformCallback: () => 1,
          async invoke(command: string) {
            if (command === "read_library")
              return {
                items: [{ ...glass, revision: "local-1" }],
                migrationDone: true,
                pinned: false,
                syncMode: "off",
              };
            if (command === "read_package")
              return {
                "manifest.json": btoa(JSON.stringify({ entry: "preview/index.html" })),
                "preview/index.html": btoa(
                  '<html><head><link rel="stylesheet" href="styles/design.css"></head><body>CSS</body></html>',
                ),
                "preview/styles/design.css": btoa('body{background:url("../img/bg.svg")}'),
                "preview/img/bg.svg": btoa('<svg xmlns="http://www.w3.org/2000/svg"/>'),
              };
            if (command === "load_custom_names") return {};
            if (command === "read_asset_details") return [];
            if (command.endsWith("|listen")) return 1;
            return false;
          },
        },
        __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
      });
    },
    { glass },
  );
  await page.goto("/");
  await enterLibrary(page);
  await page.locator("article").getByRole("button", { name: "复制", exact: true }).click();
  await expect
    .poll(() => page.evaluate(() => navigator.clipboard.readText()))
    .toContain("data:image/svg+xml;base64,");
  await page.getByRole("button", { name: "收集素材" }).click();
  await page.getByRole("button", { name: "代码", exact: true }).click();
  await page
    .getByRole("textbox", { name: "HTML 源码" })
    .fill('<img src="absent.png"><script src="missing.js"></script>');
  await page.getByRole("button", { name: "保存到组件库" }).click();
  await expect(page.getByRole("alert")).toContainText("素材缺少");
});
test("local tickets are released on leave and do not play before the dwell", async ({ page }) => {
  await page.addInitScript(
    ({ glass }) => {
      Object.assign(window, {
        isTauri: true,
        __TAURI_INTERNALS__: {
          metadata: { currentWindow: { label: "main" } },
          transformCallback: () => 1,
          async invoke(command: string, args: { session: string }) {
            if (command === "sync_library" && !document.documentElement.dataset.sync) {
              document.documentElement.dataset.sync = "pending";
              await new Promise<void>((resolve) =>
                window.addEventListener("finish-sync", () => resolve(), { once: true }),
              );
              document.documentElement.dataset.sync = "complete";
            }
            if (command === "read_library")
              return {
                items: [{
                  ...glass,
                  revision: "local",
                  versionKey: document.documentElement.dataset.nextVersion ?? glass.versionKey,
                }],
                migrationDone: true,
                repository: "studio/assets",
                syncMode: "pull",
              };
            if (command === "load_custom_names") return {};
            if (command === "read_asset_details") return [];
            if (command === "open_preview") {
              const session = String(Number(document.documentElement.dataset.opens || 0) + 1);
              document.documentElement.dataset.opens = session;
              return { url: "/local-hover", session };
            }
            if (command === "close_preview") document.documentElement.dataset.closed = args.session;
            if (command.endsWith("|listen")) return 1;
            return false;
          },
        },
        __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
      });
    },
    { glass },
  );
  await page.route("**/local-hover", (route) =>
    route.fulfill({ contentType: "text/html", body: "<p>Local draft</p>" }),
  );
  await page.goto("/");
  await enterLibrary(page);
  const card = page.locator("article.asset-card");
  await card.hover();
  await expect(page.locator("html")).toHaveAttribute("data-opens", "1");
  await expect(card.locator("iframe")).toHaveCount(0);
  await page.mouse.move(550, 80);
  await expect(page.locator("html")).toHaveAttribute("data-closed", "1");
  await card.hover();
  await expect(page.locator("html")).toHaveAttribute("data-opens", "2");
  await page.evaluate(() => window.dispatchEvent(new Event("online")));
  await expect(card.frameLocator("iframe").getByText("Local draft")).toBeVisible();
  await expect(page.locator("html")).toHaveAttribute("data-sync", "pending");
  await page.evaluate(() => window.dispatchEvent(new Event("finish-sync")));
  await expect(page.locator("html")).toHaveAttribute("data-sync", "complete");
  await expect(page.locator("html")).toHaveAttribute("data-opens", "2");
  await page.evaluate(() => {
    document.documentElement.dataset.nextVersion = "updated";
    window.dispatchEvent(new Event("online"));
  });
  await expect(card.locator("iframe")).toHaveCount(0);
  await expect(page.locator("html")).toHaveAttribute("data-closed", "2");
});

test("titlebar omits branding while welcome keeps the product title", async ({ page }) => {
  await page.goto("/");
  const bar = page.locator(".studio-titlebar");
  await expect(page.getByRole("heading", { name: /Personal Design Studio/i })).toBeVisible();
  await expect(bar.getByRole("button", { name: "进入画廊" })).toBeVisible();
  await expect(bar).not.toContainText("Personal Design Studio");
  await expect(bar.locator(".studio-mark, .studio-titlebar-name")).toHaveCount(0);
  await expect(bar.locator("[data-tauri-drag-region].studio-titlebar-drag")).toBeVisible();
});

test("category navigation swaps on pin and peek without losing counts or selection", async ({ page }) => {
  await mockDesktop(page, "hover");
  await enterLibrary(page);
  const pin = page.locator('[aria-controls="library-navigation"]');
  const side = page.getByRole("navigation", { name: "素材分类" });
  const top = page.getByRole("navigation", { name: "浏览分类" });
  await expect(side).toBeVisible();
  await expect(top).toBeHidden();
  const labels = ["全部素材", "动效", "组件", "页面", "设计系统", "视觉特效", "收藏", "外部资源库"];
  const counts = [2, 1, 1, 0, 0, 0, 0, 0];
  const expected = labels.map((label, i) => label + counts[i]);
  const rows = (nav: Locator) => nav.getByRole("button").evaluateAll((nodes) =>
    nodes.map((el) => el.textContent?.replace(/\s/g, "")),
  );
  await expect.poll(() => rows(side)).toEqual(expected);
  await side.getByRole("button", { name: "动效", exact: true }).click();
  const arrow = page.getByRole("button", { name: "分类", exact: true });
  await expect(arrow).toBeHidden();
  await pin.click();
  await expect(top).toBeHidden();
  await expect(arrow).toHaveAttribute("aria-expanded", "false");
  await arrow.hover();
  await expect(top).toBeVisible();
  await expect.poll(() => rows(top)).toEqual(expected);
  await expect(top.getByRole("button", { name: "动效", exact: true })).toHaveAttribute("aria-pressed", "true");
  await top.getByRole("button", { name: "组件", exact: true }).click();
  await expect(top).toBeHidden();
  await expect(page.locator("article.asset-card")).toHaveText(/玻璃材质/);
  await page.setViewportSize({ width: 900, height: 720 });
  await page.mouse.move(450, 70);
  const grid = page.locator(".gallery-scroll");
  const initial = await grid.boundingBox();
  await arrow.click();
  await expect(top).toBeVisible();
  expect(await grid.boundingBox()).toEqual(initial);
  await page.mouse.move(1, 145);
  await expect(side).toBeVisible();
  await expect(arrow).toBeHidden();
  await expect(top).toBeHidden();
  await expect(side.locator('[aria-current="page"]')).toHaveAccessibleName("组件");
  expect(await grid.boundingBox()).toEqual(initial);
  await page.mouse.move(550, 130);
  await expect(arrow).toBeVisible();
  await expect(top).toBeHidden();
  await arrow.click();
  await expect(top.getByRole("button", { name: "组件", exact: true })).toHaveAttribute("aria-pressed", "true");
  await pin.click();
  await expect(side).toBeVisible();
  await expect(top).toBeHidden();
  await expect(arrow).toBeHidden();
});

test("category arrow distinguishes hover from click and dismisses on Escape or outside click", async ({ page }) => {
  await page.goto("/");
  await enterLibrary(page);
  await page.locator('[aria-controls="library-navigation"]').click();
  const arrow = page.getByRole("button", { name: "分类", exact: true });
  const top = page.getByRole("navigation", { name: "浏览分类" });
  await expect(arrow).toBeVisible();
  await arrow.hover();
  await page.mouse.move(500, 300);
  await page.waitForTimeout(350);
  await expect(top).toBeHidden();
  await arrow.hover();
  await expect(top).toBeVisible();
  await top.getByRole("button", { name: "收藏", exact: true }).hover();
  await page.waitForTimeout(400);
  await expect(top).toBeVisible();
  await page.mouse.move(500, 300);
  await expect(top).toBeHidden();
  await arrow.hover();
  await expect(top).toBeVisible();
  await arrow.click();
  await page.mouse.move(500, 300);
  await page.waitForTimeout(600);
  await expect(top).toBeVisible();
  await page.locator(".library-mast h1").click();
  await expect(top).toBeHidden();
  await arrow.press("Enter");
  await expect(top).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(arrow).toBeFocused();
  await expect(top).toBeHidden();
  await arrow.click();
  await expect(top).toBeVisible();
  await arrow.click();
  await expect(top).toBeHidden();
});
