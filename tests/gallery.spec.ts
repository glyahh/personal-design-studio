import { expect, test, type Page } from "@playwright/test";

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

async function mockDesktop(page: Page, scenario: "preview" | "cached") {
  await page.addInitScript(({ glass, scenario }) => {
    const snapshot = {
      items: [glass],
      syncedAt: "2026-12-01T00:00:00Z",
      authorized: scenario === "preview",
      assetsRepository: "studio/assets",
    };
    let refreshes = 0;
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
          if (command === "open_preview") {
            if (args.versionKey !== glass.versionKey) throw "missingVersion";
            const variant = args.variantId ?? "default";
            if (variant === "clear") await new Promise((done) => setTimeout(done, 180));
            return { url: `/preview-fixture/${variant}`, session: String(variant) };
          }
          if (command === "read_variant_snippet") {
            if (args.versionKey !== glass.versionKey) throw "missingVersion";
            const variant = args.variantId;
            if (variant === "clear") await new Promise((done) => setTimeout(done, 260));
            return `<div data-material="${variant}">sample</div>`;
          }
          if (command === "close_preview") {
            const root = document.documentElement;
            root.dataset.closedPreviews = `${root.dataset.closedPreviews ?? ""} ${args.session}`;
            return;
          }
          if (command.endsWith("|listen")) return 1;
          return false;
        },
      },
      __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => {} },
    });
  }, { glass, scenario });
  await page.route("**/preview-fixture/*", (route) => {
    const variant = new URL(route.request().url()).pathname.split("/").at(-1);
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
  await page.locator('button[data-enter-gallery="true"]').click();
}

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
